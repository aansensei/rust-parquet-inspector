import { useEffect, useRef, useState } from "react";
import type {
  ColumnProfile,
  ColumnSchema,
  RowDetailResult,
} from "../types/contracts";
import type { DetailViewMode, InspectorTab } from "../types/grid";
import {
  cellValueToJsonValue,
  cellValueToRawCopyText,
  formatCellValueBrief,
  formatInteger,
  formatNumberCompact,
  formatTypeBadge,
} from "../utils/format";

interface InspectorDrawerProps {
  isOpen: boolean;
  activeTab: InspectorTab;
  columns: ColumnSchema[];
  columnVisibility: Record<string, boolean>;
  profilesByColumn: ReadonlyMap<string, ColumnProfile>;
  isLoadingProfiles: boolean;
  selectedRowOffset: number | null;
  selectedColumn: string | null;
  rowDetail: RowDetailResult | null;
  isLoadingDetail: boolean;
  detailError: string | null;
  onTabChange: (tab: InspectorTab) => void;
  onToggleColumnVisibility: (columnName: string) => void;
  onSetAllColumnsVisible: (visible: boolean) => void;
  onFocusColumn: (columnName: string) => void;
}

export function InspectorDrawer({
  isOpen,
  activeTab,
  columns,
  columnVisibility,
  profilesByColumn,
  isLoadingProfiles,
  selectedRowOffset,
  selectedColumn,
  rowDetail,
  isLoadingDetail,
  detailError,
  onTabChange,
  onToggleColumnVisibility,
  onSetAllColumnsVisible,
  onFocusColumn,
}: InspectorDrawerProps) {
  const [columnSearch, setColumnSearch] = useState("");
  const [detailViewMode, setDetailViewMode] = useState<DetailViewMode>("kv");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  if (!isOpen) {
    return null;
  }

  const normalizedSearch = columnSearch.trim().toLowerCase();
  const filteredColumns = normalizedSearch
    ? columns.filter(
        (col) =>
          col.name.toLowerCase().includes(normalizedSearch) ||
          col.rawArrowType.toLowerCase().includes(normalizedSearch),
      )
    : columns;

  const copyText = (key: string, text: string) => {
    void navigator.clipboard.writeText(text).then(() => {
      setCopiedKey(key);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopiedKey(null);
      }, 1400);
    });
  };

  const rowJsonString = (() => {
    if (!rowDetail) return "";
    const obj: Record<string, unknown> = {};
    for (const field of rowDetail.fields) {
      obj[field.column] = cellValueToJsonValue(field.value);
    }
    return JSON.stringify(obj, null, 2);
  })();

  return (
    <aside className="inspector-drawer" aria-label="Inspector Drawer">
      <div className="drawer-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "schema"}
          className={`drawer-tab${activeTab === "schema" ? " is-active" : ""}`}
          onClick={() => onTabChange("schema")}
        >
          Schema &amp; Stats
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "detail"}
          className={`drawer-tab${activeTab === "detail" ? " is-active" : ""}`}
          onClick={() => onTabChange("detail")}
        >
          Cell / Row Detail
        </button>
      </div>

      {activeTab === "schema" ? (
        <>
          <div className="drawer-toolbar">
            <input
              type="text"
              className="drawer-search"
              aria-label="Filter columns"
              placeholder="Filter columns by name or type..."
              value={columnSearch}
              onChange={(e) => setColumnSearch(e.target.value)}
            />
            <div className="drawer-actions-row">
              <span className="mono">
                {filteredColumns.length} / {columns.length} cols
                {isLoadingProfiles ? " (profiling...)" : ""}
              </span>
              <div style={{ display: "flex", gap: "4px" }}>
                <button
                  type="button"
                  className="mini-link-btn"
                  onClick={() => onSetAllColumnsVisible(true)}
                  disabled={columns.length === 0}
                >
                  Show All
                </button>
                <button
                  type="button"
                  className="mini-link-btn"
                  onClick={() => onSetAllColumnsVisible(false)}
                  disabled={columns.length === 0}
                >
                  Hide All
                </button>
              </div>
            </div>
          </div>

          <div className="drawer-scroll">
            {columns.length === 0 ? (
              <div style={{ padding: "12px", color: "var(--text-muted)" }}>
                Open a dataset to inspect column schema and statistics.
              </div>
            ) : filteredColumns.length === 0 ? (
              <div style={{ padding: "12px", color: "var(--text-muted)" }}>
                No columns match &quot;{columnSearch}&quot;.
              </div>
            ) : (
              filteredColumns.map((col) => {
                const isVisible = columnVisibility[col.name] !== false;
                const profile = profilesByColumn.get(col.name) ?? null;
                const nullPct =
                  profile && profile.totalCount > 0
                    ? ((profile.nullCount / profile.totalCount) * 100).toFixed(1)
                    : null;

                return (
                  <div key={col.name} className="schema-item">
                    <div className="schema-item-top">
                      <input
                        type="checkbox"
                        checked={isVisible}
                        onChange={() => onToggleColumnVisibility(col.name)}
                        aria-label={`Toggle ${col.name} visibility`}
                      />
                      <button
                        type="button"
                        className="schema-col-btn"
                        onClick={() => onFocusColumn(col.name)}
                        title={`Scroll to ${col.name}`}
                      >
                        {col.name}
                      </button>
                      <span className="type-badge">
                        {formatTypeBadge(col.canonicalType, col.rawArrowType)}
                      </span>
                    </div>

                    <div className="schema-item-meta">
                      <span>{col.rawArrowType}</span>
                      {profile ? (
                        <>
                          <span>null: {nullPct}%</span>
                          {profile.distinctCount !== null ? (
                            <span>
                              uniq: {formatInteger(profile.distinctCount)}
                              {profile.isDistinctApprox ? " (Approx)" : ""}
                            </span>
                          ) : null}
                          {profile.min ? (
                            <span>min: {formatCellValueBrief(profile.min)}</span>
                          ) : null}
                          {profile.max ? (
                            <span>max: {formatCellValueBrief(profile.max)}</span>
                          ) : null}
                          {profile.mean !== null ? (
                            <span>mean: {formatNumberCompact(profile.mean)}</span>
                          ) : null}
                        </>
                      ) : null}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </>
      ) : (
        <>
          <div className="drawer-toolbar">
            <div className="drawer-actions-row">
              <span className="mono">
                {selectedRowOffset !== null
                  ? `Row #${formatInteger(selectedRowOffset)}`
                  : "No row selected"}
              </span>
              <div style={{ display: "flex", gap: "4px" }}>
                <button
                  type="button"
                  className="mini-link-btn"
                  onClick={() =>
                    setDetailViewMode((m) => (m === "kv" ? "json" : "kv"))
                  }
                  disabled={!rowDetail}
                >
                  {detailViewMode === "kv" ? "JSON" : "Key-Value"}
                </button>
                <button
                  type="button"
                  className="mini-link-btn"
                  onClick={() => copyText("__row__", rowJsonString)}
                  disabled={!rowDetail}
                >
                  {copiedKey === "__row__" ? "Copied" : "Copy JSON"}
                </button>
              </div>
            </div>
          </div>

          <div className="drawer-scroll">
            {selectedRowOffset === null ? (
              <div style={{ padding: "12px", color: "var(--text-muted)" }}>
                Click any row or truncated cell in the grid to inspect full
                untruncated values.
              </div>
            ) : isLoadingDetail ? (
              <div style={{ padding: "12px", color: "var(--text-secondary)" }}>
                Loading row detail...
              </div>
            ) : detailError ? (
              <div
                style={{ padding: "12px", color: "var(--danger-rose)" }}
                role="alert"
              >
                {detailError}
              </div>
            ) : rowDetail ? (
              detailViewMode === "json" ? (
                <pre className="detail-json-pre">{rowJsonString}</pre>
              ) : (
                rowDetail.fields.map((field) => {
                  const isHighlighted = selectedColumn === field.column;
                  const rawText = cellValueToRawCopyText(field.value);
                  return (
                    <div
                      key={field.column}
                      className={`detail-kv-row${isHighlighted ? " is-highlighted" : ""}`}
                    >
                      <div className="detail-kv-head">
                        <span className="detail-kv-name" title={field.column}>
                          {field.column}
                        </span>
                        <div style={{ display: "flex", gap: "4px", alignItems: "center" }}>
                          <span className="type-badge">
                            {formatTypeBadge(
                              field.canonicalType,
                              field.rawArrowType,
                            )}
                          </span>
                          <button
                            type="button"
                            className="mini-link-btn"
                            onClick={() => copyText(field.column, rawText)}
                          >
                            {copiedKey === field.column ? "Copied" : "Copy"}
                          </button>
                        </div>
                      </div>
                      <div className="detail-kv-value">{rawText}</div>
                    </div>
                  );
                })
              )
            ) : null}
          </div>
        </>
      )}
    </aside>
  );
}
