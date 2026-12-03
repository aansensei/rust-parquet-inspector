import { invoke } from "@tauri-apps/api/core";
import type {
  ColumnProfilesRequest,
  ColumnProfilesResult,
  DatasetMetadata,
  ExportFilteredRequest,
  ExportResult,
  PageResult,
  QueryPageRequest,
  RowCountResult,
  RowDetailRequest,
  RowDetailResult,
} from "../types/contracts";

export function toErrorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return "Unknown IPC error";
}

export function loadFile(path: string): Promise<DatasetMetadata> {
  return invoke<DatasetMetadata>("load_file", { path });
}

export function switchSqliteTable(tableName: string): Promise<DatasetMetadata> {
  return invoke<DatasetMetadata>("switch_sqlite_table", { tableName });
}

export function getRowCount(generation: number): Promise<RowCountResult> {
  return invoke<RowCountResult>("get_row_count", { generation });
}

export function queryPage(req: QueryPageRequest): Promise<PageResult> {
  return invoke<PageResult>("query_page", { req });
}

export function computeColumnProfiles(
  req: ColumnProfilesRequest,
): Promise<ColumnProfilesResult> {
  return invoke<ColumnProfilesResult>("compute_column_profiles", { req });
}

export function getRowDetail(req: RowDetailRequest): Promise<RowDetailResult> {
  return invoke<RowDetailResult>("get_row_detail", { req });
}

export function exportFiltered(
  req: ExportFilteredRequest,
): Promise<ExportResult> {
  return invoke<ExportResult>("export_filtered", { req });
}
