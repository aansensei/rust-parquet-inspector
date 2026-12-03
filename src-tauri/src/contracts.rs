use datafusion::arrow::datatypes::DataType;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum CanonicalType {
    INT64,
    FLOAT64,
    UTF8,
    TIMESTAMP,
    BOOL,
    OTHER,
}

pub fn canonical_type_from_arrow(dt: &DataType) -> CanonicalType {
    match dt {
        DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int64
        | DataType::UInt8
        | DataType::UInt16
        | DataType::UInt32
        | DataType::UInt64 => CanonicalType::INT64,
        DataType::Float16 | DataType::Float32 | DataType::Float64 => CanonicalType::FLOAT64,
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => CanonicalType::UTF8,
        DataType::Timestamp(_, _) => CanonicalType::TIMESTAMP,
        DataType::Boolean => CanonicalType::BOOL,
        DataType::Dictionary(_, inner) => canonical_type_from_arrow(inner),
        _ => CanonicalType::OTHER,
    }
}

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowCountResult {
    pub generation: u64,
    pub total_rows: u64,
    pub is_row_count_exact: bool,
}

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
