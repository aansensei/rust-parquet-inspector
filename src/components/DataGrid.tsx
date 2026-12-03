import type { KeyboardEvent } from "react";
import { useEffect, useMemo, useRef } from "react";
import {
  columnResizingFeature,
  columnSizingFeature,
  columnVisibilityFeature,
  createColumnHelper,
  rowSortingFeature,
  tableFeatures,
  useTable,
} from "@tanstack/react-table";
import type {
  ColumnSizingState,
  ColumnVisibilityState,
  OnChangeFn,
  SortingState,
} from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useScaledGridScroll } from "../hooks/useScaledGridScroll";
import type {
  CellValue,
  ColumnProfile,
  ColumnSchema,
  DatasetMetadata,
  PageRow,
  SortDirection,
} from "../types/contracts";
import type {
  GridRowSlot,
  HeaderBinHover,
  HeaderTooltipState,
} from "../types/grid";
import { formatInteger } from "../utils/format";
import { CellContent } from "./CellContent";
import { ColumnHeaderCell } from "./ColumnHeaderCell";

const ROW_HEIGHT = 28;
const HEADER_HEIGHT = 76;
const ROW_GUTTER_WIDTH = 64;

const features = tableFeatures({
  columnResizingFeature,
  columnSizingFeature,
  columnVisibilityFeature,
  rowSortingFeature,
});

const columnHelper = createColumnHelper<typeof features, GridRowSlot>();

const NULL_CELL: CellValue = { kind: "null" };

function estimateColumnWidth(col: ColumnSchema): number {
  const headerMin = Math.max(110, col.name.length * 8 + 58);
  switch (col.canonicalType) {
    case "BOOL":
      return Math.min(200, Math.max(96, headerMin));
    case "INT64":
    case "FLOAT64":
      return Math.min(220, Math.max(128, headerMin));
    case "TIMESTAMP":
      return Math.min(260, Math.max(190, headerMin));
    case "UTF8":
    case "OTHER":
      return Math.min(280, Math.max(160, headerMin));
  }
}

export interface FocusColumnRequest {
  columnName: string;
  seq: number;
}

interface DataGridProps {
  metadata: DatasetMetadata | null;
  isLoadingFile: boolean;
  isLoadingFirstPage: boolean;
  queryError: string | null;
  filteredRows: number | null;
  highestKnownRowCount: number;
  cacheVersion: number;
  appliedFilterSql: string | null;
  sorting: SortingState;
  columnVisibility: ColumnVisibilityState;
  columnSizing: ColumnSizingState;
  profilesByColumn: ReadonlyMap<string, ColumnProfile>;
  isLoadingProfiles: boolean;
  selectedRowOffset: number | null;
  selectedColumn: string | null;
  focusColumnRequest: FocusColumnRequest | null;
  getRowAt: (rowOffset: number) => PageRow | null;
  ensureRange: (startRow: number, endRow: number) => void;
  onSortingChange: OnChangeFn<SortingState>;
  onColumnVisibilityChange: OnChangeFn<ColumnVisibilityState>;
  onColumnSizingChange: OnChangeFn<ColumnSizingState>;
  onSelectRowCell: (
    rowOffset: number,
    columnName: string | null,
    openDetailDrawer?: boolean,
  ) => void;
  onOpenFile: () => void;
  onResetFilter: () => void;
  onTooltipChange: (tooltip: HeaderTooltipState | null) => void;
  onTooltipBinUpdate: (columnName: string, bin: HeaderBinHover | null) => void;
}

export function DataGrid({
  metadata,
  isLoadingFile,
  isLoadingFirstPage,
  queryError,
  filteredRows,
  highestKnownRowCount,
  cacheVersion,
  appliedFilterSql,
  sorting,
  columnVisibility,
  columnSizing,
  profilesByColumn,
  isLoadingProfiles,
  selectedRowOffset,
  selectedColumn,
  focusColumnRequest,
  getRowAt,
  ensureRange,
  onSortingChange,
  onColumnVisibilityChange,
  onColumnSizingChange,
  onSelectRowCell,
  onOpenFile,
  onResetFilter,
  onTooltipChange,
  onTooltipBinUpdate,
}: DataGridProps) {
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);

  const effectiveRowCount = useMemo(() => {
    if (!metadata) return 0;
    if (filteredRows !== null) return filteredRows;
    if (appliedFilterSql === null && metadata.totalRows !== null) {
      return Math.max(metadata.totalRows, highestKnownRowCount);
    }
    return highestKnownRowCount;
  }, [metadata, filteredRows, appliedFilterSql, highestKnownRowCount]);

  const resetKey = `${metadata?.generation ?? 0}|${appliedFilterSql ?? ""}|${sorting.map((s) => `${s.id}:${s.desc ? "d" : "a"}`).join(",")}`;

  const {
    domTotalHeight,
    domScrollTop,
    logicalScrollTop,
    isScaled,
    windowStart,
    windowEnd,
    firstVisibleRow,
    bodyViewportHeight,
    scrollToRow,
    subscribeVirtualizerOffset,
  } = useScaledGridScroll({
    scrollContainerRef,
    totalRowCount: effectiveRowCount,
    rowHeight: ROW_HEIGHT,
    headerHeight: HEADER_HEIGHT,
    ensureRange,
    resetKey,
  });

  const windowRows = useMemo<GridRowSlot[]>(() => {
    if (!metadata || windowEnd <= windowStart) {
      return [];
    }
    const items: GridRowSlot[] = [];
    for (let offset = windowStart; offset < windowEnd; offset += 1) {
      items.push({
        rowOffset: offset,
        pageRow: getRowAt(offset),
      });
    }
    return items;
  }, [metadata, windowStart, windowEnd, getRowAt, cacheVersion]);

  const schemaColumns = metadata?.columns ?? [];
  const columnsByName = useMemo(() => {
    const map = new Map<string, ColumnSchema>();
    for (const col of schemaColumns) {
      map.set(col.name, col);
    }
    return map;
  }, [schemaColumns]);

  const tableColumns = useMemo(
    () =>
      columnHelper.columns(
        schemaColumns.map((schemaCol, colIndex) =>
          columnHelper.accessor(
            (slot) =>
              slot.pageRow
                ? (slot.pageRow.cells[colIndex] ?? NULL_CELL)
                : null,
            {
              id: schemaCol.name,
              size: estimateColumnWidth(schemaCol),
              minSize: 84,
              maxSize: 640,
              header: schemaCol.name,
              cell: (info) => {
                const value = info.getValue();
                if (value === null) {
                  return <div className="cell-skeleton" />;
                }
                return (
                  <CellContent
                    cell={value}
                    canonicalType={schemaCol.canonicalType}
                  />
                );
              },
            },
          ),
        ),
      ),
    [schemaColumns],
  );

  const table = useTable(
    {
      features,
      data: windowRows,
      columns: tableColumns,
      getRowId: (slot) => String(slot.rowOffset),
      state: {
        sorting,
        columnVisibility,
        columnSizing,
      },
      onSortingChange,
      onColumnVisibilityChange,
      onColumnSizingChange,
      manualSorting: true,
      columnResizeMode: "onChange",
    },
    (state) => state,
  );

  const visibleColumns = table.getVisibleLeafColumns();

  const columnVirtualizer = useVirtualizer<
    HTMLDivElement,
    HTMLTableCellElement
  >({
    count: visibleColumns.length,
    estimateSize: (index) => visibleColumns[index]?.getSize() ?? 140,
    getScrollElement: () => scrollContainerRef.current,
    horizontal: true,
    overscan: 3,
  });

  useEffect(() => {
    columnVirtualizer.measure();
  }, [columnVirtualizer, columnSizing, columnVisibility, metadata?.generation]);

  useEffect(() => {
    if (!focusColumnRequest) {
      return;
    }
    const targetIndex = visibleColumns.findIndex(
      (col) => col.id === focusColumnRequest.columnName,
    );
    if (targetIndex >= 0) {
      columnVirtualizer.scrollToIndex(targetIndex, { align: "center" });
    }
  }, [focusColumnRequest, visibleColumns, columnVirtualizer]);

  const rowVirtualizer = useVirtualizer<HTMLDivElement, HTMLTableRowElement>({
    count: windowRows.length,
    estimateSize: () => ROW_HEIGHT,
    getScrollElement: () => scrollContainerRef.current,
    observeElementOffset: (_instance, cb) => subscribeVirtualizerOffset(cb),
    scrollToFn: () => {
      // Scrolling is coordinated by useScaledGridScroll for multi-million-row datasets.
    },
    overscan: 6,
  });

  if (!metadata) {
    return (
      <section className="grid-region" aria-label="Dataset grid">
        <div className="empty-viewport">
          <div className="empty-panel">
            <h1 className="empty-title">CHRONICLEGRID // LOCAL DATA INSPECTOR</h1>
            <p className="empty-desc">
              {isLoadingFile
                ? "Opening dataset and inspecting schema..."
                : "Open or drag-and-drop a local dataset file to inspect schema, column distributions, and filtered SQL slices."}
            </p>
            <div className="format-chips">
              <span className="format-chip">.parquet</span>
              <span className="format-chip">.csv</span>
              <span className="format-chip">.tsv</span>
              <span className="format-chip">.json</span>
              <span className="format-chip">.ndjson</span>
              <span className="format-chip">.sqlite / .db</span>
            </div>
            <div>
              <button
                type="button"
                className="cmd-btn cmd-btn-primary"
                onClick={onOpenFile}
                disabled={isLoadingFile}
              >
                {isLoadingFile ? "Loading..." : "Open Dataset File"}
              </button>
            </div>
            <div className="shortcut-table">
              <span className="kbd-key">Ctrl+O</span>
              <span>Open local dataset file</span>
              <span className="kbd-key">Ctrl+Enter</span>
              <span>Execute SQL WHERE filter</span>
              <span className="kbd-key">Esc</span>
              <span>Close tooltip / drawer, or reset active filter</span>
            </div>
          </div>
        </div>
      </section>
    );
  }

  if (visibleColumns.length === 0) {
    return (
      <section className="grid-region" aria-label="Dataset grid">
        <div className="empty-viewport">
          <div className="empty-panel">
            <h2 className="empty-title">ALL COLUMNS HIDDEN</h2>
            <p className="empty-desc">
              Re-enable one or more columns in the Schema &amp; Stats tab of the
              Inspector drawer.
            </p>
          </div>
        </div>
      </section>
    );
  }

  const virtualColumns = columnVirtualizer.getVirtualItems();
  const virtualPaddingLeft =
    virtualColumns.length > 0 ? (virtualColumns[0]?.start ?? 0) : 0;
  const virtualPaddingRight =
    virtualColumns.length > 0
      ? Math.max(
          0,
          columnVirtualizer.getTotalSize() -
            (virtualColumns[virtualColumns.length - 1]?.end ?? 0),
        )
      : 0;

  const totalRowWidth = ROW_GUTTER_WIDTH + columnVirtualizer.getTotalSize();
  const tableRows = table.getRowModel().rows;
  const virtualRows = rowVirtualizer.getVirtualItems();
  const headerGroups = table.getHeaderGroups();

  const handleGridKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (effectiveRowCount <= 0) {
      return;
    }
    const pageStep = Math.max(1, Math.floor(bodyViewportHeight / ROW_HEIGHT));
    const current = selectedRowOffset ?? firstVisibleRow;

    let nextRow: number | null = null;
    if (event.key === "ArrowDown") {
      nextRow = Math.min(effectiveRowCount - 1, current + 1);
    } else if (event.key === "ArrowUp") {
      nextRow = Math.max(0, current - 1);
    } else if (event.key === "PageDown") {
      nextRow = Math.min(effectiveRowCount - 1, current + pageStep);
    } else if (event.key === "PageUp") {
      nextRow = Math.max(0, current - pageStep);
    } else if (event.key === "Home") {
      nextRow = 0;
    } else if (event.key === "End") {
      nextRow = effectiveRowCount - 1;
    }

    if (nextRow !== null) {
      event.preventDefault();
      scrollToRow(nextRow, "nearest");
      onSelectRowCell(nextRow, selectedColumn, false);
    }
  };

  return (
    <section className="grid-region" aria-label="Dataset grid">
      <div
        ref={scrollContainerRef}
        className="grid-scroll-container"
        tabIndex={0}
        onKeyDown={handleGridKeyDown}
        aria-rowcount={effectiveRowCount}
      >
        <table
          className="grid-table"
          style={{ width: `${totalRowWidth}px` }}
        >
          <thead className="grid-thead">
            {headerGroups.map((headerGroup) => (
              <tr
                key={headerGroup.id}
                className="grid-header-row"
                style={{ width: `${totalRowWidth}px` }}
              >
                <th className="grid-gutter-th" scope="col">
                  #
                </th>
                {virtualPaddingLeft > 0 ? (
                  <th
                    style={{
                      display: "flex",
                      width: `${virtualPaddingLeft}px`,
                      flexShrink: 0,
                      padding: 0,
                    }}
                    aria-hidden="true"
                  />
                ) : null}
                {virtualColumns.map((vc) => {
                  const header = headerGroup.headers[vc.index];
                  if (!header) return null;
                  const schemaCol = columnsByName.get(header.column.id);
                  if (!schemaCol) return null;
                  const sorted = header.column.getIsSorted();
                  const sortDir: SortDirection | null =
                    sorted === "asc" ? "asc" : sorted === "desc" ? "desc" : null;
                  const toggleSort = header.column.getToggleSortingHandler();

                  return (
                    <ColumnHeaderCell
                      key={header.id}
                      column={schemaCol}
                      profile={profilesByColumn.get(schemaCol.name) ?? null}
                      isLoadingProfiles={isLoadingProfiles}
                      sortDirection={sortDir}
                      width={header.getSize()}
                      isResizing={header.column.getIsResizing()}
                      onToggleSort={(event) => toggleSort?.(event)}
                      onResizeMouseDown={header.getResizeHandler()}
                      onResizeTouchStart={header.getResizeHandler()}
                      onResizeDoubleClick={() => header.column.resetSize()}
                      onTooltipChange={onTooltipChange}
                      onTooltipBinUpdate={onTooltipBinUpdate}
                    />
                  );
                })}
                {virtualPaddingRight > 0 ? (
                  <th
                    style={{
                      display: "flex",
                      width: `${virtualPaddingRight}px`,
                      flexShrink: 0,
                      padding: 0,
                    }}
                    aria-hidden="true"
                  />
                ) : null}
              </tr>
            ))}
          </thead>

          <tbody
            className="grid-tbody"
            style={{
              height: `${domTotalHeight}px`,
              width: `${totalRowWidth}px`,
            }}
          >
            {virtualRows.map((virtualRow) => {
              const row = tableRows[virtualRow.index];
              if (!row) return null;

              const rowOffset = row.original.rowOffset;
              const domY = isScaled
                ? domScrollTop + (rowOffset * ROW_HEIGHT - logicalScrollTop)
                : rowOffset * ROW_HEIGHT;
              const isRowSelected = selectedRowOffset === rowOffset;
              const visibleCells = row.getVisibleCells();

              return (
                <tr
                  key={row.id}
                  data-index={rowOffset}
                  className={`grid-tr${isRowSelected ? " is-selected" : ""}`}
                  style={{
                    transform: `translateY(${domY}px)`,
                    width: `${totalRowWidth}px`,
                  }}
                  aria-selected={isRowSelected}
                >
                  <td
                    className="grid-gutter-td"
                    onClick={() => onSelectRowCell(rowOffset, null)}
                  >
                    {formatInteger(rowOffset + 1)}
                  </td>
                  {virtualPaddingLeft > 0 ? (
                    <td
                      style={{
                        display: "flex",
                        width: `${virtualPaddingLeft}px`,
                        flexShrink: 0,
                        padding: 0,
                      }}
                      aria-hidden="true"
                    />
                  ) : null}
                  {virtualColumns.map((vc) => {
                    const cell = visibleCells[vc.index];
                    if (!cell) return null;
                    const isCellSelected =
                      isRowSelected && selectedColumn === cell.column.id;

                    return (
                      <td
                        key={cell.id}
                        className={`grid-td${isCellSelected ? " is-cell-selected" : ""}`}
                        style={{ width: `${cell.column.getSize()}px` }}
                        onClick={() =>
                          onSelectRowCell(rowOffset, cell.column.id)
                        }
                      >
                        <table.FlexRender cell={cell} />
                      </td>
                    );
                  })}
                  {virtualPaddingRight > 0 ? (
                    <td
                      style={{
                        display: "flex",
                        width: `${virtualPaddingRight}px`,
                        flexShrink: 0,
                        padding: 0,
                      }}
                      aria-hidden="true"
                    />
                  ) : null}
                </tr>
              );
            })}
          </tbody>
        </table>

        {effectiveRowCount === 0 && !isLoadingFirstPage && !isLoadingFile ? (
          <div
            className="empty-viewport"
            style={{ position: "absolute", inset: `${HEADER_HEIGHT}px 0 0 0` }}
          >
            <div className="empty-panel">
              <h2 className="empty-title">
                {queryError ? "QUERY FAILED" : "0 MATCHING ROWS"}
              </h2>
              <p className="empty-desc">
                {queryError
                  ? queryError
                  : appliedFilterSql
                    ? "The current SQL WHERE predicate matched 0 rows."
                    : "This dataset contains 0 rows."}
              </p>
              {appliedFilterSql ? (
                <div>
                  <button
                    type="button"
                    className="cmd-btn cmd-btn-primary"
                    onClick={onResetFilter}
                  >
                    Reset SQL Filter
                  </button>
                </div>
              ) : null}
            </div>
          </div>
        ) : null}

        {isLoadingFirstPage ? (
          <div
            style={{
              position: "absolute",
              top: `${HEADER_HEIGHT + 8}px`,
              right: "12px",
              padding: "3px 8px",
              background: "var(--bg-panel)",
              border: "1px solid var(--border-strong)",
              color: "var(--accent-amber)",
              fontFamily: "var(--font-mono)",
              fontSize: "11px",
              pointerEvents: "none",
            }}
          >
            Querying page 0...
          </div>
        ) : null}
      </div>
    </section>
  );
}
