use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use datafusion::arrow::array::{
    BinaryBuilder, BooleanBuilder, Float64Builder, Int64Builder, StringBuilder,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::{RecordBatch, RecordBatchOptions};
use datafusion::catalog::Session;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::datasource::{TableProvider, TableType};
use datafusion::error::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::logical_expr::Expr;
use datafusion::physical_expr::{EquivalenceProperties, PhysicalExpr};
use datafusion::physical_plan::execution_plan::{Boundedness, EmissionType};
use datafusion::physical_plan::stream::RecordBatchReceiverStreamBuilder;
use datafusion::physical_plan::{
    ChildrenPropertiesMode, DisplayAs, DisplayFormatType, ExecutionPlan, Partitioning,
    PlanProperties, ReplaceChildrenOptions, SendableRecordBatchStream,
};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

const SQLITE_SAMPLE_ROWS: usize = 2048;
const SQLITE_BATCH_SIZE: usize = 4096;

/// Quotes a SQLite table or column identifier safely using double quotes.
pub fn quote_sqlite_ident(ident: &str) -> Result<String> {
    if ident.contains('\0') {
        anyhow::bail!("SQLite identifier contains null byte");
    }
    let escaped = ident.replace('"', "\"\"");
    Ok(format!("\"{escaped}\""))
}

/// Lists all user (non-internal) tables in a SQLite database opened read-only.
pub fn list_sqlite_tables(path: &Path) -> Result<Vec<String>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open SQLite database '{}'", path.display()))?;

    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY rowid",
        )
        .context("failed to query sqlite_master")?;

    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .context("failed to read SQLite table list")?;

    let mut tables = Vec::new();
    for r in rows {
        tables.push(r.context("failed to read SQLite table name")?);
    }

    if tables.is_empty() {
        anyhow::bail!("SQLite database contains no user tables");
    }

    Ok(tables)
}

/// Counts rows in a SQLite table using `SELECT COUNT(*)`.
pub fn count_sqlite_table_rows(path: &Path, table: &str) -> Result<u64> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open SQLite database '{}'", path.display()))?;
    let quoted_table = quote_sqlite_ident(table)?;
    let sql = format!("SELECT COUNT(*) FROM {quoted_table}");
    let count: i64 = conn
        .query_row(&sql, [], |row| row.get(0))
        .with_context(|| format!("failed to count rows in SQLite table '{table}'"))?;
    Ok(count.max(0) as u64)
}

#[derive(Default, Clone, Copy)]
struct ObservedKinds {
    int_count: usize,
    real_count: usize,
    text_count: usize,
    blob_count: usize,
}

impl ObservedKinds {
    fn resolve(&self, declared_type: &str) -> DataType {
        let non_null_variants = usize::from(self.int_count > 0)
            + usize::from(self.real_count > 0)
            + usize::from(self.text_count > 0)
            + usize::from(self.blob_count > 0);

        if non_null_variants == 0 {
            return affinity_from_declared(declared_type);
        }

        if non_null_variants == 1 {
            if self.int_count > 0 {
                if declared_type.to_ascii_uppercase().contains("BOOL") {
                    return DataType::Boolean;
                }
                return DataType::Int64;
            }
            if self.real_count > 0 {
                return DataType::Float64;
            }
            if self.text_count > 0 {
                return DataType::Utf8;
            }
            return DataType::Binary;
        }

        // Int + Real promotes cleanly to Float64; any other mix falls back to Utf8.
        if self.int_count > 0 && self.real_count > 0 && self.text_count == 0 && self.blob_count == 0
        {
            return DataType::Float64;
        }

        DataType::Utf8
    }
}

fn affinity_from_declared(declared: &str) -> DataType {
    let upper = declared.trim().to_ascii_uppercase();
    if upper.contains("INT") {
        DataType::Int64
    } else if upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB") {
        DataType::Float64
    } else if upper.contains("BOOL") {
        DataType::Boolean
    } else if upper.contains("BLOB") {
        DataType::Binary
    } else {
        DataType::Utf8
    }
}

/// Ensures Arrow schema field names are unique even if a source contains duplicates.
pub fn deduplicate_column_names(raw_names: &[String]) -> Vec<String> {
    let mut used = HashSet::with_capacity(raw_names.len());
    let mut result = Vec::with_capacity(raw_names.len());
    for name in raw_names {
        let base = if name.is_empty() {
            "column"
        } else {
            name.as_str()
        };
        if used.insert(base.to_string()) {
            result.push(base.to_string());
        } else {
            let mut idx = 2usize;
            loop {
                let candidate = format!("{base}_{idx}");
                if used.insert(candidate.clone()) {
                    result.push(candidate);
                    break;
                }
                idx += 1;
            }
        }
    }
    result
}

#[derive(Debug, Clone)]
pub struct SqliteTableProvider {
    db_path: PathBuf,
    table_name: String,
    source_columns: Vec<String>,
    schema: SchemaRef,
}

impl SqliteTableProvider {
    pub fn try_new(db_path: PathBuf, table_name: String) -> Result<Self> {
        let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("failed to open SQLite database '{}'", db_path.display()))?;

        let quoted_table = quote_sqlite_ident(&table_name)?;
        let pragma_sql = format!("PRAGMA table_info({quoted_table})");
        let mut pragma_stmt = conn
            .prepare(&pragma_sql)
            .with_context(|| format!("failed to inspect columns for table '{table_name}'"))?;

        let mut col_names = Vec::new();
        let mut declared_types = Vec::new();
        let pragma_rows = pragma_stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, String>(2)?))
            })
            .with_context(|| format!("failed to read pragma rows for '{table_name}'"))?;

        for row in pragma_rows {
            let (name, decl) = row.context("failed to decode pragma column info")?;
            col_names.push(name);
            declared_types.push(decl);
        }

        if col_names.is_empty() {
            anyhow::bail!("SQLite table '{table_name}' has no columns or does not exist");
        }

        let select_cols: Vec<String> = col_names
            .iter()
            .map(|c| quote_sqlite_ident(c))
            .collect::<Result<_>>()?;
        let sample_sql = format!(
            "SELECT {} FROM {quoted_table} LIMIT {SQLITE_SAMPLE_ROWS}",
            select_cols.join(", ")
        );
        let mut sample_stmt = conn
            .prepare(&sample_sql)
            .with_context(|| format!("failed to sample SQLite table '{table_name}'"))?;

        let mut observed = vec![ObservedKinds::default(); col_names.len()];
        let mut rows = sample_stmt
            .query([])
            .with_context(|| format!("failed to execute sample query on '{table_name}'"))?;

        while let Some(row) = rows.next().context("failed to read sample SQLite row")? {
            for (idx, obs) in observed.iter_mut().enumerate() {
                match row.get_ref(idx) {
                    Ok(ValueRef::Null) => {}
                    Ok(ValueRef::Integer(_)) => obs.int_count += 1,
                    Ok(ValueRef::Real(_)) => obs.real_count += 1,
                    Ok(ValueRef::Text(_)) => obs.text_count += 1,
                    Ok(ValueRef::Blob(_)) => obs.blob_count += 1,
                    Err(e) => return Err(e).context("failed to inspect SQLite cell value"),
                }
            }
        }

        let unique_names = deduplicate_column_names(&col_names);
        let fields: Vec<Field> = unique_names
            .into_iter()
            .zip(declared_types.iter())
            .zip(observed.iter())
            .map(|((name, decl), obs)| Field::new(name, obs.resolve(decl), true))
            .collect();

        Ok(Self {
            db_path,
            table_name,
            source_columns: col_names,
            schema: Arc::new(Schema::new(fields)),
        })
    }
}

impl TableProvider for SqliteTableProvider {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    fn scan<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        _state: &'life1 dyn Session,
        projection: Option<&'life2 [usize]>,
        filters: &'life3 [Expr],
        limit: Option<usize>,
    ) -> Pin<
        Box<
            dyn Future<Output = datafusion::error::Result<Arc<dyn ExecutionPlan>>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        let db_path = self.db_path.clone();
        let table_name = self.table_name.clone();
        let full_schema = self.schema.clone();
        let source_columns = self.source_columns.clone();
        let projection_indices: Vec<usize> = match projection {
            Some(indices) => indices.to_vec(),
            None => (0..full_schema.fields().len()).collect(),
        };
        let pushdown_limit = if filters.is_empty() { limit } else { None };

        Box::pin(async move {
            let projected_fields: Vec<Field> = projection_indices
                .iter()
                .map(|&i| full_schema.field(i).clone())
                .collect();
            let projected_schema = Arc::new(Schema::new(projected_fields));
            let selected_source_cols: Vec<String> = projection_indices
                .iter()
                .map(|&i| source_columns[i].clone())
                .collect();

            Ok(Arc::new(SqliteExec {
                db_path,
                table_name,
                selected_source_cols,
                projected_schema: projected_schema.clone(),
                properties: Arc::new(PlanProperties::new(
                    EquivalenceProperties::new(projected_schema),
                    Partitioning::UnknownPartitioning(1),
                    EmissionType::Incremental,
                    Boundedness::Bounded,
                )),
                limit: pushdown_limit,
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}

#[derive(Debug, Clone)]
struct SqliteExec {
    db_path: PathBuf,
    table_name: String,
    selected_source_cols: Vec<String>,
    projected_schema: SchemaRef,
    properties: Arc<PlanProperties>,
    limit: Option<usize>,
}

impl DisplayAs for SqliteExec {
    fn fmt_as(&self, _t: DisplayFormatType, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "SqliteExec: table={}, cols={}",
            self.table_name,
            self.selected_source_cols.len()
        )
    }
}

impl ExecutionPlan for SqliteExec {
    fn name(&self) -> &str {
        "SqliteExec"
    }

    fn properties(&self) -> &Arc<PlanProperties> {
        &self.properties
    }

    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        vec![]
    }

    fn apply_expressions(
        &self,
        _f: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> datafusion::error::Result<TreeNodeRecursion>,
    ) -> datafusion::error::Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }

    fn replace_children(
        self: Arc<Self>,
        children: Vec<Arc<dyn ExecutionPlan>>,
        _options: ReplaceChildrenOptions,
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        if !children.is_empty() {
            return Err(DataFusionError::Plan(
                "SqliteExec is a leaf node and accepts no children".to_string(),
            ));
        }
        Ok(self)
    }

    #[allow(deprecated)]
    fn with_new_children(
        self: Arc<Self>,
        children: Vec<Arc<dyn ExecutionPlan>>,
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        self.replace_children(
            children,
            ReplaceChildrenOptions::new(ChildrenPropertiesMode::Recompute),
        )
    }

    fn execute(
        &self,
        partition: usize,
        _context: Arc<TaskContext>,
    ) -> datafusion::error::Result<SendableRecordBatchStream> {
        if partition != 0 {
            return Err(DataFusionError::Execution(format!(
                "SqliteExec partition {partition} out of range"
            )));
        }

        let mut builder = RecordBatchReceiverStreamBuilder::new(self.projected_schema.clone(), 4);
        let tx = builder.tx();

        let db_path = self.db_path.clone();
        let table_name = self.table_name.clone();
        let selected_cols = self.selected_source_cols.clone();
        let schema = self.projected_schema.clone();
        let limit = self.limit;

        builder.spawn_blocking(move || {
            if let Err(err) =
                stream_sqlite_batches(&db_path, &table_name, &selected_cols, &schema, limit, &tx)
            {
                let _ = tx.blocking_send(Err(DataFusionError::Execution(err.to_string())));
            }
            Ok(())
        });

        Ok(builder.build())
    }
}

fn stream_sqlite_batches(
    db_path: &Path,
    table_name: &str,
    selected_cols: &[String],
    schema: &SchemaRef,
    limit: Option<usize>,
    tx: &tokio::sync::mpsc::Sender<datafusion::error::Result<RecordBatch>>,
) -> Result<()> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("failed to open SQLite database '{}'", db_path.display()))?;
    let quoted_table = quote_sqlite_ident(table_name)?;

    let select_clause = if selected_cols.is_empty() {
        "1".to_string()
    } else {
        let quoted: Vec<String> = selected_cols
            .iter()
            .map(|c| quote_sqlite_ident(c))
            .collect::<Result<_>>()?;
        quoted.join(", ")
    };

    let sql = match limit {
        Some(n) => format!("SELECT {select_clause} FROM {quoted_table} LIMIT {n}"),
        None => format!("SELECT {select_clause} FROM {quoted_table}"),
    };

    let mut stmt = conn
        .prepare(&sql)
        .with_context(|| format!("failed to prepare SQLite scan on '{table_name}'"))?;
    let mut rows = stmt
        .query([])
        .with_context(|| format!("failed to scan SQLite table '{table_name}'"))?;

    if selected_cols.is_empty() {
        let mut count = 0usize;
        while rows.next().context("failed reading SQLite row")?.is_some() {
            count += 1;
            if count >= SQLITE_BATCH_SIZE {
                let batch = RecordBatch::try_new_with_options(
                    schema.clone(),
                    vec![],
                    &RecordBatchOptions::new().with_row_count(Some(count)),
                )
                .map_err(|e| anyhow!("failed to build empty-projection batch: {e}"))?;
                if tx.blocking_send(Ok(batch)).is_err() {
                    return Ok(());
                }
                count = 0;
            }
        }
        if count > 0 {
            let batch = RecordBatch::try_new_with_options(
                schema.clone(),
                vec![],
                &RecordBatchOptions::new().with_row_count(Some(count)),
            )
            .map_err(|e| anyhow!("failed to build trailing empty-projection batch: {e}"))?;
            let _ = tx.blocking_send(Ok(batch));
        }
        return Ok(());
    }

    let mut builders: Vec<ColBuilder> = schema
        .fields()
        .iter()
        .map(|f| ColBuilder::new(f.data_type()))
        .collect();
    let mut batch_rows = 0usize;

    while let Some(row) = rows.next().context("failed reading SQLite row")? {
        for (idx, b) in builders.iter_mut().enumerate() {
            let val = row
                .get_ref(idx)
                .with_context(|| format!("failed to read SQLite cell at col {idx}"))?;
            b.append(val);
        }
        batch_rows += 1;
        if batch_rows >= SQLITE_BATCH_SIZE {
            let arrays = builders.iter_mut().map(ColBuilder::finish).collect();
            let batch = RecordBatch::try_new(schema.clone(), arrays)
                .map_err(|e| anyhow!("failed to create SQLite RecordBatch: {e}"))?;
            if tx.blocking_send(Ok(batch)).is_err() {
                return Ok(());
            }
            batch_rows = 0;
        }
    }

    if batch_rows > 0 {
        let arrays = builders.iter_mut().map(ColBuilder::finish).collect();
        let batch = RecordBatch::try_new(schema.clone(), arrays)
            .map_err(|e| anyhow!("failed to create trailing SQLite RecordBatch: {e}"))?;
        let _ = tx.blocking_send(Ok(batch));
    }

    Ok(())
}

enum ColBuilder {
    Int64(Int64Builder),
    Float64(Float64Builder),
    Boolean(BooleanBuilder),
    Binary(BinaryBuilder),
    Utf8(StringBuilder),
}

impl ColBuilder {
    fn new(dt: &DataType) -> Self {
        match dt {
            DataType::Int64 => Self::Int64(Int64Builder::with_capacity(SQLITE_BATCH_SIZE)),
            DataType::Float64 => Self::Float64(Float64Builder::with_capacity(SQLITE_BATCH_SIZE)),
            DataType::Boolean => Self::Boolean(BooleanBuilder::with_capacity(SQLITE_BATCH_SIZE)),
            DataType::Binary => Self::Binary(BinaryBuilder::with_capacity(SQLITE_BATCH_SIZE, 1024)),
            _ => Self::Utf8(StringBuilder::with_capacity(SQLITE_BATCH_SIZE, 1024)),
        }
    }

    fn append(&mut self, val: ValueRef<'_>) {
        match self {
            Self::Int64(b) => match val {
                ValueRef::Null => b.append_null(),
                ValueRef::Integer(i) => b.append_value(i),
                ValueRef::Real(f) => b.append_value(f as i64),
                ValueRef::Text(bytes) => match std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.trim().parse::<i64>().ok())
                {
                    Some(i) => b.append_value(i),
                    None => b.append_null(),
                },
                ValueRef::Blob(_) => b.append_null(),
            },
            Self::Float64(b) => match val {
                ValueRef::Null => b.append_null(),
                ValueRef::Integer(i) => b.append_value(i as f64),
                ValueRef::Real(f) => b.append_value(f),
                ValueRef::Text(bytes) => match std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                {
                    Some(f) => b.append_value(f),
                    None => b.append_null(),
                },
                ValueRef::Blob(_) => b.append_null(),
            },
            Self::Boolean(b) => match val {
                ValueRef::Null => b.append_null(),
                ValueRef::Integer(i) => b.append_value(i != 0),
                ValueRef::Real(f) => b.append_value(f != 0.0),
                ValueRef::Text(bytes) => match std::str::from_utf8(bytes).ok() {
                    Some(s) if s.eq_ignore_ascii_case("true") || s == "1" => b.append_value(true),
                    Some(s) if s.eq_ignore_ascii_case("false") || s == "0" => b.append_value(false),
                    _ => b.append_null(),
                },
                ValueRef::Blob(_) => b.append_null(),
            },
            Self::Binary(b) => match val {
                ValueRef::Null => b.append_null(),
                ValueRef::Blob(bytes) => b.append_value(bytes),
                ValueRef::Text(bytes) => b.append_value(bytes),
                ValueRef::Integer(i) => b.append_value(i.to_le_bytes()),
                ValueRef::Real(f) => b.append_value(f.to_le_bytes()),
            },
            Self::Utf8(b) => match val {
                ValueRef::Null => b.append_null(),
                ValueRef::Integer(i) => b.append_value(i.to_string()),
                ValueRef::Real(f) => b.append_value(f.to_string()),
                ValueRef::Text(bytes) => b.append_value(String::from_utf8_lossy(bytes)),
                ValueRef::Blob(bytes) => {
                    let mut hex = String::with_capacity(bytes.len() * 2 + 2);
                    hex.push_str("0x");
                    for byte in bytes {
                        use std::fmt::Write as _;
                        let _ = write!(hex, "{byte:02x}");
                    }
                    b.append_value(hex);
                }
            },
        }
    }

    fn finish(&mut self) -> Arc<dyn datafusion::arrow::array::Array> {
        match self {
            Self::Int64(b) => Arc::new(b.finish()),
            Self::Float64(b) => Arc::new(b.finish()),
            Self::Boolean(b) => Arc::new(b.finish()),
            Self::Binary(b) => Arc::new(b.finish()),
            Self::Utf8(b) => Arc::new(b.finish()),
        }
    }
}
