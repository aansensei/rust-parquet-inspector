# ChronicleGrid IPC Contracts (Rust <-> TypeScript)

All Tauri command payloads cross the IPC boundary as JSON.
Every Rust struct uses `#[serde(rename_all = "camelCase")]`.
For Rust enum struct variants under `#[serde(tag = "kind", rename_all = "camelCase")]`, each struct variant (or `#[serde(rename = "...")]` on multi-word fields) MUST also use camelCase field serialization so JavaScript receives camelCase keys (`isTruncated`, `fullByteLength`, `byteLength`).

## 1. Error Contract and Generation Semantics

- **Error Contract**: Every command returns `Result<T, String>` in Rust. On failure, Tauri rejects the frontend `invoke()` promise with a descriptive string naming the failed operation and its cause, for example:
  - `"load_file failed: unsupported extension '.xlsx'"`
  - `"switch_sqlite_table failed: table 'users' does not exist"`
  - `"query_page failed: invalid filter expression: ..."`
  - `"query_page failed: stale generation 2 (active generation is 3)"`
  - `"export_filtered failed: cannot write to path ..."`
- **Generation Counter (`generation: u64`)**:
  - Starts at `1` on first successful `load_file` and increments monotonically on every `load_file` or `switch_sqlite_table`.
  - Requests (`get_row_count`, `query_page`, `compute_column_profiles`, `get_row_detail`, `export_filtered`) pass `generation`.
  - If the backend receives a stale generation, it returns an explicit error naming the stale vs active generation. The frontend MUST also discard any in-flight responses whose returned `generation` does not match the currently active dataset generation.

## 2. Canonical Types and Schema

### CanonicalType

Canonical column classification mapped from Arrow `DataType` in Rust (`datafusion::arrow::datatypes::DataType`):

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum CanonicalType {
    INT64,
    FLOAT64,
    UTF8,
    TIMESTAMP,
    BOOL,
    OTHER,
}
```

```ts
export type CanonicalType =
  | "INT64"
  | "FLOAT64"
  | "UTF8"
  | "TIMESTAMP"
  | "BOOL"
  | "OTHER";
```

Mapping guidance:
- `INT64`: `Int8`, `Int16`, `Int32`, `Int64`, `UInt8`, `UInt16`, `UInt32`, `UInt64`.
- `FLOAT64`: `Float16`, `Float32`, `Float64`.
- `UTF8`: `Utf8`, `LargeUtf8`, `Utf8View`.
- `TIMESTAMP`: `Timestamp(_, _)`.
- `BOOL`: `Boolean`.
- `OTHER`: `Date32`, `Date64`, `Time*`, `Duration*`, `Interval*`, `Decimal128`, `Decimal256`, `Binary`, `LargeBinary`, `FixedSizeBinary`, `List`, `LargeList`, `Struct`, `Map`, `Union`, `Dictionary` (or unwrap Dictionary to value type when appropriate), `Null`, etc. Always populate `rawArrowType` with the Arrow `DataType` display string so the UI can show exact type details.

### DatasetFormat and ColumnSchema

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DatasetFormat {
    Parquet,
    Csv,
    Tsv,
    Json,
    Ndjson,
    Sqlite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchema {
    pub name: String,
    pub canonical_type: CanonicalType,
    pub raw_arrow_type: String,
    pub nullable: bool,
}
```

```ts
export type DatasetFormat =
  | "parquet"
  | "csv"
  | "tsv"
  | "json"
  | "ndjson"
  | "sqlite";

export interface ColumnSchema {
  name: string;
  canonicalType: CanonicalType;
  rawArrowType: string;
  nullable: boolean;
}
```

## 3. CellValue Representation

JSON numbers cannot represent `NaN`, `Infinity`, `-Infinity`, or integers above `Number.MAX_SAFE_INTEGER` (`2^53 - 1 = 9007199254740991`) without precision loss.
`CellValue` is an explicitly tagged union (`kind` discriminant) so every special value, 64-bit integer, decimal, timestamp with unit/timezone, and truncated preview is unambiguous.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CellValue {
    Null,
    Nan,
    Inf,
    NegInf,
    Bool {
        value: bool,
    },
    /// Finite IEEE 754 f64 only. Non-finite floats MUST use Nan, Inf, or NegInf.
    Float64 {
        value: f64,
    },
    /// Stringified integer so values outside [-(2^53 - 1), 2^53 - 1] retain exact precision.
    Int64 {
        value: String,
    },
    /// Exact formatted decimal string (e.g. Decimal128 / Decimal256).
    Decimal {
        value: String,
    },
    #[serde(rename_all = "camelCase")]
    Timestamp {
        value: String,
        unit: String,
        timezone: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    String {
        value: String,
        is_truncated: bool,
        full_byte_length: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Binary {
        preview: String,
        byte_length: u64,
        is_truncated: bool,
    },
    /// Fallback for Date, List, Struct, Map, etc.
    #[serde(rename_all = "camelCase")]
    Other {
        value: String,
        is_truncated: bool,
        full_byte_length: Option<u64>,
    },
}
```

```ts
export type CellValue =
  | { kind: "null" }
  | { kind: "nan" }
  | { kind: "inf" }
  | { kind: "negInf" }
  | { kind: "bool"; value: boolean }
  | { kind: "float64"; value: number }
  | { kind: "int64"; value: string }
  | { kind: "decimal"; value: string }
  | { kind: "timestamp"; value: string; unit: string; timezone: string | null }
  | {
      kind: "string";
      value: string;
      isTruncated: boolean;
      fullByteLength: number | null;
    }
  | {
      kind: "binary";
      preview: string;
      byteLength: number;
      isTruncated: boolean;
    }
  | {
      kind: "other";
      value: string;
      isTruncated: boolean;
      fullByteLength: number | null;
    };
```

Truncation policy:
- In `query_page`, `String`, `Binary`, and `Other` values longer than the grid cell preview threshold (recommended: 256 characters for text, 64 bytes hex/base64 preview for binary) SHOULD be truncated with `isTruncated: true` and `fullByteLength` (or `byteLength`) populated.
- In `get_row_detail`, `String` and `Other` values MUST be returned untruncated (`isTruncated: false`) so the Row Detail drawer displays the full cell payload.

## 4. Query, Filter, and Sort Primitives

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortSpec {
    pub column: String,
    pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FilterOp {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    Contains,
    IsNull,
    IsNotNull,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnFilter {
    pub column: String,
    pub op: FilterOp,
    pub value: Option<String>,
}
```

```ts
export type SortDirection = "asc" | "desc";

export interface SortSpec {
  column: string;
  direction: SortDirection;
}

export type FilterOp =
  | "eq"
  | "neq"
  | "gt"
  | "gte"
  | "lt"
  | "lte"
  | "contains"
  | "isNull"
  | "isNotNull";

export interface ColumnFilter {
  column: string;
  op: FilterOp;
  value: string | null;
}
```

Security and validation rules:
- `SortSpec.column` MUST be validated against known `DatasetMetadata.columns` names and quoted safely as a SQL identifier on the backend (never interpolated as raw SQL).
- `ColumnFilter.column` MUST likewise be validated against known column names and bound/escaped safely.
- Optional `filterSql` (a SQL `WHERE` predicate string entered in the filter bar) MUST be parsed/validated as a single boolean expression without semicolons or DDL/DML statements before execution in DataFusion.

## 5. Command Specifications

Tauri v2 maps Rust snake_case parameter names to camelCase keys in JavaScript `invoke(command, args)`.

### 5.1 `load_file`

Loads a local dataset file (`.parquet`, `.csv`, `.tsv`, `.json`, `.ndjson`, `.jsonl`, `.sqlite`, `.db`, `.sqlite3`) and registers it under a new `generation`.
For `.parquet`, `totalRows` and `isRowCountExact` can be populated immediately from Parquet footer metadata. For formats requiring a scan (`.csv`, `.tsv`, `.json`, `.ndjson`, `.sqlite`), `load_file` MAY return `totalRows: null, isRowCountExact: false` so initial load stays fast, followed by `get_row_count(generation)`.
For `.sqlite` / `.db` files, `sqliteTables` lists user tables and `activeTable` is set to the first table (empty tables list returns an error).

- **Invoke**: `invoke<DatasetMetadata>("load_file", { path })`
- **Rust signature**: `async fn load_file(state: State<'_, AppState>, path: String) -> Result<DatasetMetadata, String>`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetMetadata {
    pub generation: u64,
    pub file_name: String,
    pub file_path: String,
    pub file_size_bytes: u64,
    pub format: DatasetFormat,
    pub total_rows: Option<u64>,
    pub is_row_count_exact: bool,
    pub columns: Vec<ColumnSchema>,
    pub sqlite_tables: Vec<String>,
    pub active_table: Option<String>,
    pub load_time_ms: f64,
}
```

```ts
export interface DatasetMetadata {
  generation: number;
  fileName: string;
  filePath: string;
  fileSizeBytes: number;
  format: DatasetFormat;
  totalRows: number | null;
  isRowCountExact: boolean;
  columns: ColumnSchema[];
  sqliteTables: string[];
  activeTable: string | null;
  loadTimeMs: number;
}
```

### 5.2 `switch_sqlite_table`

Switches the active table within the currently loaded SQLite database, incrementing `generation` and returning updated `DatasetMetadata`.

- **Invoke**: `invoke<DatasetMetadata>("switch_sqlite_table", { tableName })`
- **Rust signature**: `async fn switch_sqlite_table(state: State<'_, AppState>, table_name: String) -> Result<DatasetMetadata, String>`

### 5.3 `get_row_count`

Computes or returns the exact total row count for the active dataset matching `generation`.

- **Invoke**: `invoke<RowCountResult>("get_row_count", { generation })`
- **Rust signature**: `async fn get_row_count(state: State<'_, AppState>, generation: u64) -> Result<RowCountResult, String>`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowCountResult {
    pub generation: u64,
    pub total_rows: u64,
    pub is_row_count_exact: bool,
}
```

```ts
export interface RowCountResult {
  generation: number;
  totalRows: number;
  isRowCountExact: boolean;
}
```

### 5.4 `query_page`

Executes a paginated, optionally filtered and sorted slice query against the active dataset.
Each `PageRow.cells` array aligns 1:1 by index with `DatasetMetadata.columns`.

- **Invoke**: `invoke<PageResult>("query_page", { req })`
- **Rust signature**: `async fn query_page(state: State<'_, AppState>, req: QueryPageRequest) -> Result<PageResult, String>`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryPageRequest {
    pub generation: u64,
    pub offset: u64,
    pub limit: u64,
    #[serde(default)]
    pub sorts: Vec<SortSpec>,
    #[serde(default)]
    pub filter_sql: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub column_filters: Vec<ColumnFilter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRow {
    pub row_index: u64,
    pub cells: Vec<CellValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageResult {
    pub generation: u64,
    pub filtered_rows: Option<u64>,
    pub is_filtered_count_exact: bool,
    pub query_time_ms: f64,
    pub offset: u64,
    pub rows: Vec<PageRow>,
}
```

```ts
export interface QueryPageRequest {
  generation: number;
  offset: number;
  limit: number;
  sorts?: SortSpec[];
  filterSql?: string | null;
  search?: string | null;
  columnFilters?: ColumnFilter[];
}

export interface PageRow {
  rowIndex: number;
  cells: CellValue[];
}

export interface PageResult {
  generation: number;
  filteredRows: number | null;
  isFilteredCountExact: boolean;
  queryTimeMs: number;
  offset: number;
  rows: PageRow[];
}
```

### 5.5 `compute_column_profiles`

Computes summary statistics, null/NaN/Inf counts, approximate or exact distinct counts, top values, and numeric/temporal histograms for requested columns (or all columns when `columns` is omitted/null).

- **Invoke**: `invoke<ColumnProfilesResult>("compute_column_profiles", { req })`
- **Rust signature**: `async fn compute_column_profiles(state: State<'_, AppState>, req: ColumnProfilesRequest) -> Result<ColumnProfilesResult, String>`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnProfilesRequest {
    pub generation: u64,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub bins: Option<u32>,
    #[serde(default)]
    pub filter_sql: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub column_filters: Vec<ColumnFilter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistogramBin {
    pub label: String,
    pub range_min: Option<f64>,
    pub range_max: Option<f64>,
    pub count: u64,
    pub normalized: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopValueEntry {
    pub value: CellValue,
    pub label: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnProfile {
    pub column: String,
    pub canonical_type: CanonicalType,
    pub total_count: u64,
    pub null_count: u64,
    pub distinct_count: Option<u64>,
    pub is_distinct_approx: bool,
    pub min: Option<CellValue>,
    pub max: Option<CellValue>,
    pub mean: Option<f64>,
    pub std_dev: Option<f64>,
    pub nan_count: Option<u64>,
    pub inf_count: Option<u64>,
    pub histogram: Vec<HistogramBin>,
    pub top_values: Vec<TopValueEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnProfilesResult {
    pub generation: u64,
    pub compute_time_ms: f64,
    pub profiles: Vec<ColumnProfile>,
}
```

```ts
export interface ColumnProfilesRequest {
  generation: number;
  columns?: string[] | null;
  bins?: number | null;
  filterSql?: string | null;
  search?: string | null;
  columnFilters?: ColumnFilter[];
}

export interface HistogramBin {
  label: string;
  rangeMin: number | null;
  rangeMax: number | null;
  count: number;
  normalized: number;
}

export interface TopValueEntry {
  value: CellValue;
  label: string;
  count: number;
}

export interface ColumnProfile {
  column: string;
  canonicalType: CanonicalType;
  totalCount: number;
  nullCount: number;
  distinctCount: number | null;
  isDistinctApprox: boolean;
  min: CellValue | null;
  max: CellValue | null;
  mean: number | null;
  stdDev: number | null;
  nanCount: number | null;
  infCount: number | null;
  histogram: HistogramBin[];
  topValues: TopValueEntry[];
}

export interface ColumnProfilesResult {
  generation: number;
  computeTimeMs: number;
  profiles: ColumnProfile[];
}
```

### 5.6 `get_row_detail`

Fetches a single row at `rowOffset` (0-based index within the active filtered and sorted query) with untruncated text/other cell values for the Row Detail drawer.

- **Invoke**: `invoke<RowDetailResult>("get_row_detail", { req })`
- **Rust signature**: `async fn get_row_detail(state: State<'_, AppState>, req: RowDetailRequest) -> Result<RowDetailResult, String>`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDetailRequest {
    pub generation: u64,
    pub row_offset: u64,
    #[serde(default)]
    pub sorts: Vec<SortSpec>,
    #[serde(default)]
    pub filter_sql: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub column_filters: Vec<ColumnFilter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDetailField {
    pub column: String,
    pub canonical_type: CanonicalType,
    pub raw_arrow_type: String,
    pub value: CellValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDetailResult {
    pub generation: u64,
    pub row_offset: u64,
    pub fields: Vec<RowDetailField>,
}
```

```ts
export interface RowDetailRequest {
  generation: number;
  rowOffset: number;
  sorts?: SortSpec[];
  filterSql?: string | null;
  search?: string | null;
  columnFilters?: ColumnFilter[];
}

export interface RowDetailField {
  column: string;
  canonicalType: CanonicalType;
  rawArrowType: string;
  value: CellValue;
}

export interface RowDetailResult {
  generation: number;
  rowOffset: number;
  fields: RowDetailField[];
}
```

### 5.7 `export_filtered`

Exports the active filtered and sorted dataset to `outputPath` in the requested format.

- **Invoke**: `invoke<ExportResult>("export_filtered", { req })`
- **Rust signature**: `async fn export_filtered(state: State<'_, AppState>, req: ExportFilteredRequest) -> Result<ExportResult, String>`

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ExportFormat {
    Csv,
    Parquet,
    Json,
    Ndjson,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportFilteredRequest {
    pub generation: u64,
    pub output_path: String,
    pub format: ExportFormat,
    #[serde(default)]
    pub sorts: Vec<SortSpec>,
    #[serde(default)]
    pub filter_sql: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub column_filters: Vec<ColumnFilter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub generation: u64,
    pub output_path: String,
    pub format: ExportFormat,
    pub rows_exported: u64,
    pub bytes_written: u64,
    pub export_time_ms: f64,
}
```

```ts
export type ExportFormat = "csv" | "parquet" | "json" | "ndjson";

export interface ExportFilteredRequest {
  generation: number;
  outputPath: string;
  format: ExportFormat;
  sorts?: SortSpec[];
  filterSql?: string | null;
  search?: string | null;
  columnFilters?: ColumnFilter[];
}

export interface ExportResult {
  generation: number;
  outputPath: string;
  format: ExportFormat;
  rowsExported: number;
  bytesWritten: number;
  exportTimeMs: number;
}
```
