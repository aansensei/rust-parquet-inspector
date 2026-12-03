use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{anyhow, Context, Result};
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::config::CsvOptions;
use datafusion::dataframe::DataFrameWriteOptions;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use datafusion::prelude::{
    CsvReadOptions, JsonReadOptions, ParquetReadOptions, SessionConfig, SessionContext,
};

use crate::cells::array_cell_to_value;
use crate::contracts::{
    canonical_type_from_arrow, ColumnSchema, DatasetFormat, DatasetMetadata, ExportFilteredRequest,
    ExportFormat, ExportResult, PageResult, PageRow, QueryPageRequest, RowCountResult,
    RowDetailField, RowDetailRequest, RowDetailResult,
};
use crate::json_loader::{
    inspect_json_kind, stream_array_to_ndjson, validate_ndjson_file, JsonKind,
};
use crate::sql_guard::{apply_filters, apply_sorts, compute_filter_key};
use crate::sqlite_provider::{count_sqlite_table_rows, list_sqlite_tables, SqliteTableProvider};
use crate::state::{ActiveDataset, AppState, PendingDataset, SqliteDatasetInfo};

const TABLE_NAME: &str = "data";
const UTF8_CHECK_BYTES: usize = 64 * 1024;
static EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempExportGuard {
    path: PathBuf,
    armed: bool,
}

impl TempExportGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempExportGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Converts a local filesystem path into a properly percent-encoded `file:///` URL
/// so DataFusion's ListingTableUrl handles spaces, Unicode, and Windows drive letters.
pub fn path_to_file_url(path: &Path) -> Result<String> {
    let abs = std::path::absolute(path)
        .with_context(|| format!("failed to resolve absolute path '{}'", path.display()))?;
    let raw = abs.to_string_lossy();
    let normalized = if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{stripped}")
    } else if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        raw.into_owned()
    };

    let slash_path = normalized.replace('\\', "/");
    let mut encoded = String::with_capacity(slash_path.len() + 16);
    if slash_path.starts_with('/') {
        encoded.push_str("file://");
    } else {
        encoded.push_str("file:///");
    }

    for (idx, ch) in slash_path.char_indices() {
        let is_drive_colon = ch == ':' && idx == 1;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '/') || is_drive_colon
        {
            encoded.push(ch);
        } else {
            let mut utf8 = [0u8; 4];
            let bytes = ch.encode_utf8(&mut utf8).as_bytes();
            for &b in bytes {
                use std::fmt::Write as _;
                let _ = write!(encoded, "%{b:02X}");
            }
        }
    }

    Ok(encoded)
}

fn validate_file_utf8_prefix(path: &Path) -> Result<()> {
    let mut file =
        File::open(path).with_context(|| format!("failed to open file '{}'", path.display()))?;
    let mut buf = vec![0u8; UTF8_CHECK_BYTES];
    let n = file
        .read(&mut buf)
        .with_context(|| format!("failed to read file '{}'", path.display()))?;
    let slice = &buf[..n];
    match std::str::from_utf8(slice) {
        Ok(_) => Ok(()),
        Err(err) if err.error_len().is_none() => {
            // Incomplete multi-byte sequence right at the 64 KiB boundary is valid.
            Ok(())
        }
        Err(_) => Err(anyhow!("file is not valid UTF-8")),
    }
}

fn schema_to_columns(schema: &SchemaRef) -> Vec<ColumnSchema> {
    schema
        .fields()
        .iter()
        .map(|f| ColumnSchema {
            name: f.name().clone(),
            canonical_type: canonical_type_from_arrow(f.data_type()),
            raw_arrow_type: f.data_type().to_string(),
            nullable: f.is_nullable(),
        })
        .collect()
}

fn detect_format(path: &Path) -> Result<(DatasetFormat, String)> {
    let ext_os = path
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(|| anyhow!("file has no extension"))?;
    let dotted = format!(".{ext_os}");
    let lower = ext_os.to_ascii_lowercase();
    let fmt = match lower.as_str() {
        "parquet" => DatasetFormat::Parquet,
        "csv" => DatasetFormat::Csv,
        "tsv" => DatasetFormat::Tsv,
        "json" => DatasetFormat::Json,
        "jsonl" | "ndjson" => DatasetFormat::Ndjson,
        "sqlite" | "db" | "sqlite3" => DatasetFormat::Sqlite,
        _ => anyhow::bail!("unsupported extension '.{ext_os}'"),
    };
    Ok((fmt, dotted))
}

fn make_session_context() -> SessionContext {
    let config = SessionConfig::new().with_target_partitions(4);
    SessionContext::new_with_config(config)
}

fn canonicalize_lossy(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    let ca = canonicalize_lossy(a);
    let cb = canonicalize_lossy(b);
    if cfg!(windows) {
        ca.to_string_lossy()
            .eq_ignore_ascii_case(&cb.to_string_lossy())
    } else {
        ca == cb
    }
}

pub async fn load_file(state: &AppState, path_str: String) -> Result<DatasetMetadata> {
    let start = Instant::now();
    let path = PathBuf::from(&path_str);

    let (file_name, file_size_bytes, format, ext_dotted, canonical_path) =
        tokio::task::spawn_blocking({
            let p = path.clone();
            move || -> Result<(String, u64, DatasetFormat, String, PathBuf)> {
                let meta = std::fs::metadata(&p)
                    .with_context(|| format!("cannot access '{}'", p.display()))?;
                if !meta.is_file() {
                    anyhow::bail!("path '{}' is not a regular file", p.display());
                }
                let size = meta.len();
                if size == 0 {
                    anyhow::bail!("file '{}' is empty (0 bytes)", p.display());
                }
                let (fmt, ext) = detect_format(&p)?;
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| p.display().to_string());
                let canon = canonicalize_lossy(&p);
                Ok((name, size, fmt, ext, canon))
            }
        })
        .await
        .map_err(|e| anyhow!("file inspection task panicked: {e}"))??;

    let ctx = make_session_context();
    let mut total_rows: Option<u64> = None;
    let mut is_row_count_exact = false;
    let mut temp_file = None;
    let mut sqlite_tables = Vec::new();
    let mut active_table = None;
    let mut sqlite_info = None;

    match format {
        DatasetFormat::Parquet => {
            let p_clone = path.clone();
            let row_count = tokio::task::spawn_blocking(move || -> Result<u64> {
                let file = File::open(&p_clone)
                    .with_context(|| format!("failed to open Parquet '{}'", p_clone.display()))?;
                let reader = SerializedFileReader::new(file)
                    .map_err(|e| anyhow!("invalid or corrupt Parquet file: {e}"))?;
                let rows = reader.metadata().file_metadata().num_rows();
                Ok(rows.max(0) as u64)
            })
            .await
            .map_err(|e| anyhow!("Parquet metadata task panicked: {e}"))??;

            let url = path_to_file_url(&path)?;
            let opts = ParquetReadOptions::default().file_extension(&ext_dotted);
            ctx.register_parquet(TABLE_NAME, &url, opts)
                .await
                .map_err(|e| anyhow!("failed to register Parquet file: {e}"))?;
            total_rows = Some(row_count);
            is_row_count_exact = true;
        }
        DatasetFormat::Csv | DatasetFormat::Tsv => {
            let p_clone = path.clone();
            tokio::task::spawn_blocking(move || validate_file_utf8_prefix(&p_clone))
                .await
                .map_err(|e| anyhow!("CSV UTF-8 check task panicked: {e}"))??;

            let delim = if format == DatasetFormat::Tsv {
                b'\t'
            } else {
                b','
            };
            let url = path_to_file_url(&path)?;
            let opts = CsvReadOptions::new()
                .has_header(true)
                .delimiter(delim)
                .file_extension(&ext_dotted);
            ctx.register_csv(TABLE_NAME, &url, opts)
                .await
                .map_err(|e| anyhow!("failed to register CSV/TSV file: {e}"))?;
        }
        DatasetFormat::Ndjson => {
            let p_clone = path.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                validate_file_utf8_prefix(&p_clone)?;
                validate_ndjson_file(&p_clone)
            })
            .await
            .map_err(|e| anyhow!("NDJSON inspection task panicked: {e}"))??;

            let url = path_to_file_url(&path)?;
            let opts = JsonReadOptions::default().file_extension(&ext_dotted);
            ctx.register_json(TABLE_NAME, &url, opts)
                .await
                .map_err(|e| anyhow!("failed to register NDJSON file: {e}"))?;
        }
        DatasetFormat::Json => {
            let p_clone = path.clone();
            let (kind, converted_guard) = tokio::task::spawn_blocking(move || -> Result<_> {
                validate_file_utf8_prefix(&p_clone)?;
                let kind = inspect_json_kind(&p_clone)?;
                match kind {
                    JsonKind::Array => {
                        let guard = stream_array_to_ndjson(&p_clone)?;
                        Ok((kind, Some(Arc::new(guard))))
                    }
                    JsonKind::Ndjson => Ok((kind, None)),
                }
            })
            .await
            .map_err(|e| anyhow!("JSON conversion task panicked: {e}"))??;

            match kind {
                JsonKind::Array => {
                    let guard = converted_guard
                        .ok_or_else(|| anyhow!("internal error: missing converted NDJSON guard"))?;
                    let url = path_to_file_url(&guard.path)?;
                    let opts = JsonReadOptions::default().file_extension(".ndjson");
                    ctx.register_json(TABLE_NAME, &url, opts)
                        .await
                        .map_err(|e| anyhow!("failed to register converted JSON file: {e}"))?;
                    temp_file = Some(guard);
                }
                JsonKind::Ndjson => {
                    let url = path_to_file_url(&path)?;
                    let opts = JsonReadOptions::default().file_extension(&ext_dotted);
                    ctx.register_json(TABLE_NAME, &url, opts)
                        .await
                        .map_err(|e| anyhow!("failed to register JSON file: {e}"))?;
                }
            }
        }
        DatasetFormat::Sqlite => {
            let p_clone = path.clone();
            let (tables, provider) = tokio::task::spawn_blocking(move || -> Result<_> {
                let tables = list_sqlite_tables(&p_clone)?;
                let first = tables[0].clone();
                let provider = SqliteTableProvider::try_new(p_clone, first)?;
                Ok((tables, provider))
            })
            .await
            .map_err(|e| anyhow!("SQLite open task panicked: {e}"))??;

            let first_table = tables[0].clone();
            ctx.register_table(TABLE_NAME, Arc::new(provider))
                .map_err(|e| anyhow!("failed to register SQLite table '{first_table}': {e}"))?;

            sqlite_info = Some(SqliteDatasetInfo {
                db_path: canonical_path.clone(),
                tables: tables.clone(),
            });
            sqlite_tables = tables;
            active_table = Some(first_table);
        }
    }

    let table_df = ctx
        .table(TABLE_NAME)
        .await
        .context("failed to inspect registered table schema")?;
    let arrow_schema: SchemaRef = Arc::new(table_df.schema().as_arrow().clone());
    if arrow_schema.fields().is_empty() {
        anyhow::bail!("dataset contains 0 columns");
    }
    let columns = schema_to_columns(&arrow_schema);

    let metadata = DatasetMetadata {
        generation: 0,
        file_name,
        file_path: path_str,
        file_size_bytes,
        format,
        total_rows,
        is_row_count_exact,
        columns,
        sqlite_tables,
        active_table,
        load_time_ms: start.elapsed().as_secs_f64() * 1000.0,
    };

    let committed = state
        .commit_dataset(PendingDataset {
            ctx,
            table_name: TABLE_NAME.to_string(),
            arrow_schema,
            metadata,
            source_path: canonical_path,
            temp_file,
            sqlite_info,
        })
        .await;

    Ok(committed)
}

pub async fn switch_sqlite_table(state: &AppState, table_name: String) -> Result<DatasetMetadata> {
    let start = Instant::now();
    let current = state.get_active_any().await?;
    let sqlite_info = current
        .sqlite_info
        .clone()
        .ok_or_else(|| anyhow!("active dataset is not a SQLite database"))?;

    if !sqlite_info.tables.iter().any(|t| t == &table_name) {
        anyhow::bail!("table '{table_name}' does not exist");
    }

    let db_path = sqlite_info.db_path.clone();
    let selected_table = table_name.clone();
    let provider =
        tokio::task::spawn_blocking(move || SqliteTableProvider::try_new(db_path, selected_table))
            .await
            .map_err(|e| anyhow!("SQLite table switch panicked: {e}"))??;

    let ctx = make_session_context();
    ctx.register_table(TABLE_NAME, Arc::new(provider))
        .map_err(|e| anyhow!("failed to register SQLite table '{table_name}': {e}"))?;

    let table_df = ctx
        .table(TABLE_NAME)
        .await
        .context("failed to inspect SQLite table schema")?;
    let arrow_schema: SchemaRef = Arc::new(table_df.schema().as_arrow().clone());
    if arrow_schema.fields().is_empty() {
        anyhow::bail!("SQLite table '{table_name}' contains 0 columns");
    }
    let columns = schema_to_columns(&arrow_schema);

    let mut metadata = current.metadata.clone();
    metadata.generation = 0;
    metadata.total_rows = None;
    metadata.is_row_count_exact = false;
    metadata.columns = columns;
    metadata.active_table = Some(table_name);
    metadata.load_time_ms = start.elapsed().as_secs_f64() * 1000.0;

    let committed = state
        .commit_dataset(PendingDataset {
            ctx,
            table_name: TABLE_NAME.to_string(),
            arrow_schema,
            metadata,
            source_path: current.source_path.clone(),
            temp_file: None,
            sqlite_info: Some(sqlite_info),
        })
        .await;

    Ok(committed)
}

pub async fn get_row_count(state: &AppState, generation: u64) -> Result<RowCountResult> {
    let ds = state.get_dataset(generation).await?;

    if let Some(cached) = *ds.total_rows_cache.lock().await {
        return Ok(RowCountResult {
            generation,
            total_rows: cached,
            is_row_count_exact: true,
        });
    }

    let total =
        if let (Some(sqlite), Some(active_table)) = (&ds.sqlite_info, &ds.metadata.active_table) {
            let db_path = sqlite.db_path.clone();
            let tbl = active_table.clone();
            tokio::task::spawn_blocking(move || count_sqlite_table_rows(&db_path, &tbl))
                .await
                .map_err(|e| anyhow!("SQLite row count panicked: {e}"))??
        } else {
            let df = ds
                .ctx
                .table(&ds.table_name)
                .await
                .context("failed to open table for row count")?;
            let count = df.count().await.context("failed to count dataset rows")?;
            count as u64
        };

    *ds.total_rows_cache.lock().await = Some(total);
    Ok(RowCountResult {
        generation,
        total_rows: total,
        is_row_count_exact: true,
    })
}

async fn resolve_filtered_count(
    ds: &ActiveDataset,
    filter_key: &str,
    has_filters: bool,
    filtered_df: &datafusion::dataframe::DataFrame,
) -> Result<(Option<u64>, bool)> {
    if !has_filters {
        let cached = *ds.total_rows_cache.lock().await;
        return Ok((cached, cached.is_some()));
    }

    if let Some(&cached) = ds.filtered_count_cache.lock().await.get(filter_key) {
        return Ok((Some(cached), true));
    }

    let count = filtered_df
        .clone()
        .count()
        .await
        .context("failed to count filtered rows")? as u64;
    ds.filtered_count_cache
        .lock()
        .await
        .insert(filter_key.to_string(), count);
    Ok((Some(count), true))
}

pub async fn query_page(state: &AppState, req: QueryPageRequest) -> Result<PageResult> {
    let start = Instant::now();
    let ds = state.get_dataset(req.generation).await?;

    let base_df = ds
        .ctx
        .table(&ds.table_name)
        .await
        .context("failed to open active table")?;

    let filtered_df = apply_filters(
        base_df,
        &ds.metadata.columns,
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    )?;

    let has_filters = req
        .filter_sql
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || req.search.as_deref().is_some_and(|s| !s.trim().is_empty())
        || !req.column_filters.is_empty();

    let filter_key = compute_filter_key(
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    );

    let sorted_df = apply_sorts(filtered_df.clone(), &ds.metadata.columns, &req.sorts)?;

    let limit_val = usize::try_from(req.limit).unwrap_or(usize::MAX);
    let offset_val = usize::try_from(req.offset).unwrap_or(usize::MAX);

    let paged_df = sorted_df
        .limit(offset_val, Some(limit_val))
        .context("failed to apply pagination limit/offset")?;

    let batches = paged_df
        .collect()
        .await
        .context("failed to execute page query")?;

    let mut rows = Vec::new();
    let mut row_cursor = req.offset;
    for batch in &batches {
        for r in 0..batch.num_rows() {
            let mut cells = Vec::with_capacity(batch.num_columns());
            for c in 0..batch.num_columns() {
                cells.push(array_cell_to_value(batch.column(c).as_ref(), r, true)?);
            }
            rows.push(PageRow {
                row_index: row_cursor,
                cells,
            });
            row_cursor += 1;
        }
    }

    let (filtered_rows, is_filtered_count_exact) =
        if has_filters && req.offset == 0 && (rows.len() as u64) < req.limit {
            let exact = rows.len() as u64;
            ds.filtered_count_cache
                .lock()
                .await
                .insert(filter_key, exact);
            (Some(exact), true)
        } else {
            resolve_filtered_count(&ds, &filter_key, has_filters, &filtered_df).await?
        };

    Ok(PageResult {
        generation: req.generation,
        filtered_rows,
        is_filtered_count_exact,
        query_time_ms: start.elapsed().as_secs_f64() * 1000.0,
        offset: req.offset,
        rows,
    })
}

pub async fn get_row_detail(state: &AppState, req: RowDetailRequest) -> Result<RowDetailResult> {
    let ds = state.get_dataset(req.generation).await?;

    let base_df = ds
        .ctx
        .table(&ds.table_name)
        .await
        .context("failed to open active table")?;

    let filtered_df = apply_filters(
        base_df,
        &ds.metadata.columns,
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    )?;

    let sorted_df = apply_sorts(filtered_df, &ds.metadata.columns, &req.sorts)?;
    let offset_val = usize::try_from(req.row_offset).unwrap_or(usize::MAX);

    let batches = sorted_df
        .limit(offset_val, Some(1))
        .context("failed to apply row detail offset")?
        .collect()
        .await
        .context("failed to fetch row detail")?;

    let batch = batches
        .into_iter()
        .find(|b| b.num_rows() > 0)
        .ok_or_else(|| anyhow!("row at offset {} does not exist", req.row_offset))?;

    let mut fields = Vec::with_capacity(ds.metadata.columns.len());
    for (idx, col_schema) in ds.metadata.columns.iter().enumerate() {
        let value = array_cell_to_value(batch.column(idx).as_ref(), 0, false)?;
        fields.push(RowDetailField {
            column: col_schema.name.clone(),
            canonical_type: col_schema.canonical_type,
            raw_arrow_type: col_schema.raw_arrow_type.clone(),
            value,
        });
    }

    Ok(RowDetailResult {
        generation: req.generation,
        row_offset: req.row_offset,
        fields,
    })
}

pub async fn export_filtered(state: &AppState, req: ExportFilteredRequest) -> Result<ExportResult> {
    let start = Instant::now();
    let ds = state.get_dataset(req.generation).await?;
    let out_path = PathBuf::from(&req.output_path);

    let (parent_dir, temp_path) = tokio::task::spawn_blocking({
        let out = out_path.clone();
        let src = ds.source_path.clone();
        let fmt = req.format;
        move || -> Result<(PathBuf, PathBuf)> {
            if paths_refer_to_same_file(&out, &src) {
                anyhow::bail!("cannot overwrite the active source file");
            }
            let parent = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .ok_or_else(|| anyhow!("output path has no destination directory"))?
                .to_path_buf();
            let meta = std::fs::metadata(&parent).with_context(|| {
                format!(
                    "destination directory '{}' does not exist",
                    parent.display()
                )
            })?;
            if !meta.is_dir() {
                anyhow::bail!("destination '{}' is not a directory", parent.display());
            }

            let seq = EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let ext = match fmt {
                ExportFormat::Csv => "csv",
                ExportFormat::Parquet => "parquet",
                ExportFormat::Json | ExportFormat::Ndjson => "ndjson",
            };
            let temp = parent.join(format!(
                ".chroniclegrid_tmp_{}_{}.{ext}",
                std::process::id(),
                seq
            ));
            Ok((parent, temp))
        }
    })
    .await
    .map_err(|e| anyhow!("export path validation panicked: {e}"))??;

    let _ = parent_dir;
    let mut temp_guard = TempExportGuard::new(temp_path.clone());

    let base_df = ds
        .ctx
        .table(&ds.table_name)
        .await
        .context("failed to open active table for export")?;
    let filtered_df = apply_filters(
        base_df,
        &ds.metadata.columns,
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    )?;
    let sorted_df = apply_sorts(filtered_df, &ds.metadata.columns, &req.sorts)?;

    let rows_exported = sorted_df
        .clone()
        .count()
        .await
        .context("failed to count rows for export")? as u64;

    let write_opts = DataFrameWriteOptions::new().with_single_file_output(true);
    let temp_str = temp_path
        .to_str()
        .ok_or_else(|| anyhow!("temporary export path is not valid UTF-8"))?
        .to_string();

    match req.format {
        ExportFormat::Parquet => {
            sorted_df
                .write_parquet(&temp_str, write_opts, None)
                .await
                .map_err(|e| anyhow!("failed to write Parquet export: {e}"))?;
        }
        ExportFormat::Csv => {
            let csv_opts = CsvOptions {
                has_header: Some(true),
                ..Default::default()
            };
            sorted_df
                .write_csv(&temp_str, write_opts, Some(csv_opts))
                .await
                .map_err(|e| anyhow!("failed to write CSV export: {e}"))?;
        }
        ExportFormat::Ndjson => {
            sorted_df
                .write_json(&temp_str, write_opts, None)
                .await
                .map_err(|e| anyhow!("failed to write NDJSON export: {e}"))?;
        }
        ExportFormat::Json => {
            sorted_df
                .write_json(&temp_str, write_opts, None)
                .await
                .map_err(|e| anyhow!("failed to write JSON export: {e}"))?;
            let json_array_temp = temp_path.with_extension("json");
            let mut array_guard = TempExportGuard::new(json_array_temp.clone());
            let ndjson_src = temp_path.clone();
            let json_dst = json_array_temp.clone();
            tokio::task::spawn_blocking(move || ndjson_to_json_array(&ndjson_src, &json_dst))
                .await
                .map_err(|e| anyhow!("JSON array formatting panicked: {e}"))??;

            let bytes_written = tokio::task::spawn_blocking({
                let dst = out_path.clone();
                let src_tmp = json_array_temp.clone();
                move || -> Result<u64> {
                    std::fs::rename(&src_tmp, &dst)
                        .with_context(|| format!("cannot write to path '{}'", dst.display()))?;
                    let meta = std::fs::metadata(&dst)?;
                    Ok(meta.len())
                }
            })
            .await
            .map_err(|e| anyhow!("atomic rename panicked: {e}"))??;

            array_guard.disarm();
            return Ok(ExportResult {
                generation: req.generation,
                output_path: req.output_path,
                format: req.format,
                rows_exported,
                bytes_written,
                export_time_ms: start.elapsed().as_secs_f64() * 1000.0,
            });
        }
    }

    let bytes_written = tokio::task::spawn_blocking({
        let dst = out_path.clone();
        let src_tmp = temp_path.clone();
        move || -> Result<u64> {
            std::fs::rename(&src_tmp, &dst)
                .with_context(|| format!("cannot write to path '{}'", dst.display()))?;
            let meta = std::fs::metadata(&dst)?;
            Ok(meta.len())
        }
    })
    .await
    .map_err(|e| anyhow!("atomic rename panicked: {e}"))??;

    temp_guard.disarm();

    Ok(ExportResult {
        generation: req.generation,
        output_path: req.output_path,
        format: req.format,
        rows_exported,
        bytes_written,
        export_time_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

fn ndjson_to_json_array(ndjson_path: &Path, json_path: &Path) -> Result<()> {
    let in_file = File::open(ndjson_path)
        .with_context(|| format!("failed to open temp NDJSON '{}'", ndjson_path.display()))?;
    let reader = BufReader::with_capacity(64 * 1024, in_file);

    let out_file = File::create(json_path)
        .with_context(|| format!("failed to create temp JSON '{}'", json_path.display()))?;
    let mut writer = BufWriter::with_capacity(64 * 1024, out_file);

    writer.write_all(b"[\n")?;
    let mut first = true;
    for line_res in reader.lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !first {
            writer.write_all(b",\n")?;
        }
        first = false;
        writer.write_all(trimmed.as_bytes())?;
    }
    writer.write_all(b"\n]\n")?;
    writer.flush()?;
    Ok(())
}
