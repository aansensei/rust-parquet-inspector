import type { FormEvent, KeyboardEvent } from "react";
import type { DatasetMetadata } from "../types/contracts";
import type { NoticeBanner } from "../types/grid";

interface TopCommandBarProps {
  metadata: DatasetMetadata | null;
  isLoadingFile: boolean;
  isExporting: boolean;
  sqlInput: string;
  appliedFilterSql: string | null;
  sqlError: string | null;
  loadError: string | null;
  notice: NoticeBanner | null;
  isDrawerOpen: boolean;
  visibleColumnCount: number;
  onOpenFile: () => void;
  onSelectSqliteTable: (tableName: string) => void;
  onSqlInputChange: (value: string) => void;
  onRunSql: () => void;
  onClearSql: () => void;
  onClearSqlError: () => void;
  onClearLoadError: () => void;
  onDismissNotice: () => void;
  onExport: () => void;
  onToggleDrawer: () => void;
}

export function TopCommandBar({
  metadata,
  isLoadingFile,
  isExporting,
  sqlInput,
  appliedFilterSql,
  sqlError,
  loadError,
  notice,
  isDrawerOpen,
  visibleColumnCount,
  onOpenFile,
  onSelectSqliteTable,
  onSqlInputChange,
  onRunSql,
  onClearSql,
  onClearSqlError,
  onClearLoadError,
  onDismissNotice,
  onExport,
  onToggleDrawer,
}: TopCommandBarProps) {
  const hasDataset = metadata !== null;
  const isSqlite =
    metadata?.format === "sqlite" && metadata.sqliteTables.length > 0;
  const canClearSql = sqlInput.trim().length > 0 || appliedFilterSql !== null;

  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onRunSql();
  };

  const handleInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      onRunSql();
    }
  };

  return (
    <header className="top-bar-wrap">
      <div className="top-bar">
        <div className="brand-mark">
          <span className="brand-dot" aria-hidden="true" />
          <span>ChronicleGrid</span>
        </div>

        <button
          type="button"
          className="cmd-btn cmd-btn-primary"
          onClick={onOpenFile}
          disabled={isLoadingFile}
          title="Open dataset file (Ctrl+O)"
        >
          {isLoadingFile ? "Loading..." : "Open File"}
        </button>

        {isSqlite && metadata ? (
          <select
            aria-label="SQLite table"
            className="sqlite-select"
            value={metadata.activeTable ?? metadata.sqliteTables[0] ?? ""}
            onChange={(e) => onSelectSqliteTable(e.target.value)}
            disabled={isLoadingFile}
            title="Switch active SQLite table"
          >
            {metadata.sqliteTables.map((tableName) => (
              <option key={tableName} value={tableName}>
                {tableName}
              </option>
            ))}
          </select>
        ) : null}

        <form
          className={`sql-form${sqlError ? " has-error" : ""}`}
          onSubmit={handleSubmit}
        >
          <span className="sql-prefix">SELECT * FROM data WHERE</span>
          <input
            type="text"
            className="sql-input"
            aria-label="SQL WHERE predicate"
            value={sqlInput}
            onChange={(e) => onSqlInputChange(e.target.value)}
            onKeyDown={handleInputKeyDown}
            placeholder={
              hasDataset
                ? "e.g. amount > 100 AND status IS NOT NULL"
                : "Load a dataset to filter with SQL WHERE..."
            }
            disabled={!hasDataset}
            spellCheck={false}
            autoComplete="off"
          />
          {canClearSql ? (
            <button
              type="button"
              className="sql-inline-btn"
              onClick={onClearSql}
              disabled={!hasDataset}
              title="Clear SQL filter"
            >
              Clear
            </button>
          ) : null}
          <button
            type="submit"
            className="sql-inline-btn run"
            disabled={!hasDataset}
            title="Run SQL filter (Enter or Ctrl+Enter)"
          >
            Run
          </button>
        </form>

        <button
          type="button"
          className="cmd-btn"
          onClick={onExport}
          disabled={!hasDataset || isExporting || isLoadingFile}
          title="Export filtered rows (.parquet, .csv, .json, .ndjson)"
        >
          {isExporting ? "Exporting..." : "Export"}
        </button>

        <button
          type="button"
          className={`cmd-btn${isDrawerOpen ? " cmd-btn-active" : ""}`}
          onClick={onToggleDrawer}
          aria-expanded={isDrawerOpen}
          title="Toggle right inspector drawer"
        >
          Inspector
          {metadata ? (
            <span className="mono">
              {visibleColumnCount}/{metadata.columns.length}
            </span>
          ) : null}
        </button>
      </div>

      {sqlError ? (
        <div className="sql-error-strip" role="alert">
          <span>SQL ERROR: {sqlError}</span>
          <button
            type="button"
            className="strip-dismiss-btn"
            onClick={onClearSqlError}
          >
            Dismiss
          </button>
        </div>
      ) : null}

      {loadError ? (
        <div className="sql-error-strip" role="alert">
          <span>LOAD ERROR: {loadError}</span>
          <button
            type="button"
            className="strip-dismiss-btn"
            onClick={onClearLoadError}
          >
            Dismiss
          </button>
        </div>
      ) : null}

      {notice ? (
        <div className={`notice-strip ${notice.kind}`} role="status">
          <span>{notice.message}</span>
          <button
            type="button"
            className="strip-dismiss-btn"
            onClick={onDismissNotice}
          >
            Dismiss
          </button>
        </div>
      ) : null}
    </header>
  );
}
