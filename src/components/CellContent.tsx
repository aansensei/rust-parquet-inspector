import type { CanonicalType, CellValue } from "../types/contracts";
import { isNumericCanonicalType } from "../utils/format";

interface CellContentProps {
  cell: CellValue;
  canonicalType: CanonicalType;
}

export function CellContent({ cell, canonicalType }: CellContentProps) {
  const alignRight =
    cell.kind === "int64" ||
    cell.kind === "float64" ||
    cell.kind === "decimal" ||
    (cell.kind !== "null" &&
      cell.kind !== "string" &&
      isNumericCanonicalType(canonicalType));

  switch (cell.kind) {
    case "null":
      return (
        <div className={`cell-inner${alignRight ? " align-right" : ""}`}>
          <span className="cell-pill null">null</span>
        </div>
      );
    case "nan":
      return (
        <div className="cell-inner align-right">
          <span className="cell-pill nan">NaN</span>
        </div>
      );
    case "inf":
      return (
        <div className="cell-inner align-right">
          <span className="cell-pill inf">+Inf</span>
        </div>
      );
    case "negInf":
      return (
        <div className="cell-inner align-right">
          <span className="cell-pill inf">-Inf</span>
        </div>
      );
    case "bool":
      return (
        <div className="cell-inner">
          <span
            className={`cell-pill ${cell.value ? "bool-true" : "bool-false"}`}
          >
            {cell.value ? "true" : "false"}
          </span>
        </div>
      );
    case "float64":
      return (
        <div className="cell-inner align-right">
          <span className="cell-text">{String(cell.value)}</span>
        </div>
      );
    case "int64":
    case "decimal":
      return (
        <div className="cell-inner align-right">
          <span className="cell-text">{cell.value}</span>
        </div>
      );
    case "timestamp":
      return (
        <div className="cell-inner">
          <span
            className="cell-text"
            title={
              cell.timezone
                ? `${cell.value} (${cell.unit}, ${cell.timezone})`
                : `${cell.value} (${cell.unit})`
            }
          >
            {cell.value}
          </span>
        </div>
      );
    case "string":
      if (cell.value === "") {
        return (
          <div className="cell-inner">
            <span className="cell-pill empty-str">&quot;&quot;</span>
          </div>
        );
      }
      return (
        <div className="cell-inner">
          <span className="cell-text">{cell.value}</span>
          {cell.isTruncated ? (
            <span
              className="cell-pill trunc"
              title="Truncated preview; click cell to load full value"
            >
              +{cell.fullByteLength !== null ? `${cell.fullByteLength}B` : "trunc"}
            </span>
          ) : null}
        </div>
      );
    case "binary":
      return (
        <div className="cell-inner">
          <span className="cell-text">{cell.preview}</span>
          {cell.isTruncated ? (
            <span
              className="cell-pill trunc"
              title={`Binary ${cell.byteLength} bytes; click cell to inspect`}
            >
              {cell.byteLength}B
            </span>
          ) : null}
        </div>
      );
    case "other":
      return (
        <div className="cell-inner">
          <span className="cell-text">{cell.value}</span>
          {cell.isTruncated ? (
            <span
              className="cell-pill trunc"
              title="Truncated value; click cell to inspect full payload"
            >
              trunc
            </span>
          ) : null}
        </div>
      );
  }
}
