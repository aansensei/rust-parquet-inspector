export type CanonicalType =
  | "INT64"
  | "FLOAT64"
  | "UTF8"
  | "TIMESTAMP"
  | "BOOL"
  | "OTHER";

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

export interface RowCountResult {
  generation: number;
  totalRows: number;
  isRowCountExact: boolean;
}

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
