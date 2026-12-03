import type {
  CanonicalType,
  CellValue,
  ExportFormat,
} from "../types/contracts";

const SUPPORTED_EXTENSIONS = new Set([
  "parquet",
  "csv",
  "tsv",
  "json",
  "ndjson",
  "jsonl",
  "sqlite",
  "db",
  "sqlite3",
]);

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const units = ["KiB", "MiB", "GiB", "TiB"];
  let value = bytes / 1024;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value.toFixed(value >= 100 ? 0 : value >= 10 ? 1 : 2)} ${units[unitIndex]}`;
}

export function formatInteger(value: number): string {
  return new Intl.NumberFormat("en-US").format(value);
}

export function formatDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) {
    return "0 ms";
  }
  if (ms < 1) {
    return `${ms.toFixed(2)} ms`;
  }
  if (ms < 1000) {
    return `${ms.toFixed(1)} ms`;
  }
  return `${(ms / 1000).toFixed(2)} s`;
}

export function formatNumberCompact(value: number): string {
  if (!Number.isFinite(value)) {
    return String(value);
  }
  if (Math.abs(value) >= 1_000_000 || (value !== 0 && Math.abs(value) < 0.001)) {
    return value.toExponential(3);
  }
  if (Number.isInteger(value)) {
    return formatInteger(value);
  }
  return value.toLocaleString("en-US", { maximumFractionDigits: 4 });
}

export function formatTypeBadge(
  canonicalType: CanonicalType,
  rawArrowType: string,
): string {
  switch (canonicalType) {
    case "INT64":
      return "i64";
    case "FLOAT64":
      return "f64";
    case "UTF8":
      return "str";
    case "TIMESTAMP":
      return "ts";
    case "BOOL":
      return "bool";
    case "OTHER":
      return rawArrowType.length > 14
        ? `${rawArrowType.slice(0, 12)}..`
        : rawArrowType;
  }
}

export function isNumericCanonicalType(canonicalType: CanonicalType): boolean {
  return canonicalType === "INT64" || canonicalType === "FLOAT64";
}

export function formatCellValueBrief(cell: CellValue): string {
  switch (cell.kind) {
    case "null":
      return "null";
    case "nan":
      return "NaN";
    case "inf":
      return "+Inf";
    case "negInf":
      return "-Inf";
    case "bool":
      return cell.value ? "true" : "false";
    case "float64":
      return formatNumberCompact(cell.value);
    case "int64":
    case "decimal":
      return cell.value;
    case "timestamp":
      return cell.value;
    case "string":
      return cell.value === "" ? '""' : cell.value;
    case "binary":
      return cell.preview;
    case "other":
      return cell.value;
  }
}

export function cellValueToJsonValue(cell: CellValue): unknown {
  switch (cell.kind) {
    case "null":
      return null;
    case "nan":
      return "NaN";
    case "inf":
      return "Infinity";
    case "negInf":
      return "-Infinity";
    case "bool":
    case "float64":
      return cell.value;
    case "int64":
    case "decimal":
      return cell.value;
    case "timestamp":
      return cell.timezone ? `${cell.value} (${cell.timezone})` : cell.value;
    case "string":
    case "other":
      return cell.value;
    case "binary":
      return {
        preview: cell.preview,
        byteLength: cell.byteLength,
      };
  }
}

export function cellValueToRawCopyText(cell: CellValue): string {
  switch (cell.kind) {
    case "null":
      return "null";
    case "nan":
      return "NaN";
    case "inf":
      return "Infinity";
    case "negInf":
      return "-Infinity";
    case "bool":
      return cell.value ? "true" : "false";
    case "float64":
      return String(cell.value);
    case "int64":
    case "decimal":
    case "timestamp":
    case "string":
    case "other":
      return cell.value;
    case "binary":
      return cell.preview;
  }
}

export function inferExportFormatFromPath(
  filePath: string,
): ExportFormat | null {
  const dotIdx = filePath.lastIndexOf(".");
  if (dotIdx === -1) {
    return null;
  }
  const ext = filePath.slice(dotIdx + 1).toLowerCase();
  if (ext === "parquet") return "parquet";
  if (ext === "csv") return "csv";
  if (ext === "json") return "json";
  if (ext === "ndjson" || ext === "jsonl") return "ndjson";
  return null;
}

export function isSupportedDatasetPath(filePath: string): boolean {
  const dotIdx = filePath.lastIndexOf(".");
  if (dotIdx === -1) {
    return false;
  }
  const ext = filePath.slice(dotIdx + 1).toLowerCase();
  return SUPPORTED_EXTENSIONS.has(ext);
}

export function getFileStem(fileName: string): string {
  const dotIdx = fileName.lastIndexOf(".");
  if (dotIdx <= 0) {
    return fileName || "dataset";
  }
  return fileName.slice(0, dotIdx);
}

export function truncateMiddlePath(filePath: string, maxLen = 48): string {
  if (filePath.length <= maxLen) {
    return filePath;
  }
  const head = Math.floor((maxLen - 3) * 0.4);
  const tail = maxLen - 3 - head;
  return `${filePath.slice(0, head)}...${filePath.slice(filePath.length - tail)}`;
}
