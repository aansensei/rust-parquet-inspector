use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::prelude::SessionContext;
use tokio::sync::{Mutex, RwLock, Semaphore};

use crate::contracts::{ColumnProfile, DatasetMetadata};

/// Deletes a temporary converted file when the owning dataset is dropped or replaced.
#[derive(Debug)]
pub struct TempFileGuard {
    pub path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Debug, Clone)]
pub struct SqliteDatasetInfo {
    pub db_path: PathBuf,
    pub tables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileCacheKey {
    pub filter_key: String,
    pub column: String,
    pub bins: u32,
}

pub struct ActiveDataset {
    pub generation: u64,
    pub ctx: SessionContext,
    pub table_name: String,
    pub arrow_schema: SchemaRef,
    pub metadata: DatasetMetadata,
    pub source_path: PathBuf,
    pub temp_file: Option<Arc<TempFileGuard>>,
    pub sqlite_info: Option<SqliteDatasetInfo>,
    pub total_rows_cache: Mutex<Option<u64>>,
    pub filtered_count_cache: Mutex<HashMap<String, u64>>,
    pub profile_cache: Mutex<HashMap<ProfileCacheKey, ColumnProfile>>,
}

pub struct PendingDataset {
    pub ctx: SessionContext,
    pub table_name: String,
    pub arrow_schema: SchemaRef,
    pub metadata: DatasetMetadata,
    pub source_path: PathBuf,
    pub temp_file: Option<Arc<TempFileGuard>>,
    pub sqlite_info: Option<SqliteDatasetInfo>,
}

pub struct AppState {
    generation: AtomicU64,
    active: RwLock<Option<Arc<ActiveDataset>>>,
    pub profile_semaphore: Arc<Semaphore>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            generation: AtomicU64::new(0),
            active: RwLock::new(None),
            profile_semaphore: Arc::new(Semaphore::new(4)),
        }
    }

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Clones the active dataset Arc if present and drops the read lock immediately.
    pub async fn get_active_any(&self) -> Result<Arc<ActiveDataset>> {
        let guard = self.active.read().await;
        let ds = guard
            .as_ref()
            .cloned()
            .ok_or_else(|| anyhow!("no dataset is currently loaded"))?;
        drop(guard);
        Ok(ds)
    }

    /// Clones the active dataset Arc only if its generation matches, dropping the lock immediately.
    pub async fn get_dataset(&self, expected_generation: u64) -> Result<Arc<ActiveDataset>> {
        let ds = self.get_active_any().await?;
        if ds.generation != expected_generation {
            anyhow::bail!(
                "stale generation {expected_generation} (active generation is {})",
                ds.generation
            );
        }
        Ok(ds)
    }

    /// Commits a newly loaded dataset, incrementing generation atomically.
    /// Previous active dataset stays untouched if loading fails before this call.
    pub async fn commit_dataset(&self, pending: PendingDataset) -> DatasetMetadata {
        let mut guard = self.active.write().await;
        let next_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;

        let mut metadata = pending.metadata;
        metadata.generation = next_gen;

        let initial_total = metadata.total_rows;
        let dataset = Arc::new(ActiveDataset {
            generation: next_gen,
            ctx: pending.ctx,
            table_name: pending.table_name,
            arrow_schema: pending.arrow_schema,
            metadata: metadata.clone(),
            source_path: pending.source_path,
            temp_file: pending.temp_file,
            sqlite_info: pending.sqlite_info,
            total_rows_cache: Mutex::new(initial_total),
            filtered_count_cache: Mutex::new(HashMap::new()),
            profile_cache: Mutex::new(HashMap::new()),
        });

        *guard = Some(dataset);
        drop(guard);
        metadata
    }
}
