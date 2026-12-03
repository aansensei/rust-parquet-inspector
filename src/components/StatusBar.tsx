import type { DatasetMetadata } from "../types/contracts";
import {
  formatBytes,
  formatDurationMs,
  formatInteger,
  truncateMiddlePath,
} from "../utils/format";

interface StatusBarProps {
  metadata: DatasetMetadata | null;
  isCountingRows: boolean;
  filteredRows: number | null;
  isFilteredCountExact: boolean;
  lastQueryTimeMs: number | null;
  hasActiveFilter: boolean;
  isLoadingAnyPage: boolean;
}

export function StatusBar({
  metadata,
  isCountingRows,
  filteredRows,
  isFilteredCountExact,
  lastQueryTimeMs,
  hasActiveFilter,
  isLoadingAnyPage,
}: StatusBarProps) {
  const totalDisplay = (() => {
    if (!metadata) return "--";
    if (metadata.totalRows === null || isCountingRows || !metadata.isRowCountExact) {
      return metadata.totalRows !== null
        ? `${formatInteger(metadata.totalRows)} (Counting...)`
        : "Counting...";
    }
    return formatInteger(metadata.totalRows);
  })();

  const filteredDisplay = (() => {
    if (!metadata) return "--";
    if (filteredRows === null) {
      return hasActiveFilter ? "Counting..." : totalDisplay;
    }
    if (!isFilteredCountExact) {
      return `~${formatInteger(filteredRows)}`;
    }
    return formatInteger(filteredRows);
  })();

  return (
    <footer className="status-bar">
      <div className="status-group">
        <span
          className="status-item mono"
          title={metadata?.filePath ?? "No dataset loaded"}
        >
          {metadata ? truncateMiddlePath(metadata.filePath, 54) : "No file loaded"}
        </span>

        {metadata ? (
          <>
            <span className="status-sep">|</span>
            <span className="status-item mono">
              {metadata.format.toUpperCase()}
              {metadata.activeTable ? `:${metadata.activeTable}` : ""}
            </span>
            <span className="status-sep">|</span>
            <span className="status-item mono">
              {formatBytes(metadata.fileSizeBytes)}
            </span>
            <span className="status-sep">|</span>
            <span className="status-item mono">
              Rows:{" "}
              <span
                className={
                  totalDisplay.includes("Counting")
                    ? "status-counting"
                    : "status-accent"
                }
              >
                {filteredDisplay}
              </span>
              {" / "}
              <span
                className={
                  totalDisplay.includes("Counting") ? "status-counting" : ""
                }
              >
                {totalDisplay}
              </span>
            </span>
            <span className="status-sep">|</span>
            <span className="status-item mono">
              Load: {formatDurationMs(metadata.loadTimeMs)}
            </span>
            <span className="status-sep">|</span>
            <span className="status-item mono">
              Query:{" "}
              {lastQueryTimeMs !== null
                ? formatDurationMs(lastQueryTimeMs)
                : isLoadingAnyPage
                  ? "..."
                  : "--"}
            </span>
          </>
        ) : null}
      </div>

      <div className="status-group">
        <span className="status-item mono">
          Ctrl+O: Open | Ctrl+Enter: Run SQL | Esc: Reset
        </span>
      </div>
    </footer>
  );
}
