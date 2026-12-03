import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  ColumnSizingState,
  ColumnVisibilityState,
  SortingState,
} from "@tanstack/react-table";
import { toErrorMessage } from "./api/commands";
import { pickOpenDatasetFile } from "./api/dialogs";
import { DataGrid } from "./components/DataGrid";
import type { FocusColumnRequest } from "./components/DataGrid";
import { DropOverlay } from "./components/DropOverlay";
import { InspectorDrawer } from "./components/InspectorDrawer";
import { ProfileTooltip } from "./components/ProfileTooltip";
import { StatusBar } from "./components/StatusBar";
import { TopCommandBar } from "./components/TopCommandBar";
import { useColumnProfiles } from "./hooks/useColumnProfiles";
import { useDataset } from "./hooks/useDataset";
import { useDragDrop } from "./hooks/useDragDrop";
import { useExport } from "./hooks/useExport";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { usePageCache } from "./hooks/usePageCache";
import { useRowDetail } from "./hooks/useRowDetail";
import type { SortSpec } from "./types/contracts";
import type {
  HeaderBinHover,
  HeaderTooltipState,
  InspectorTab,
  NoticeBanner,
} from "./types/grid";

export function App() {
  const {
    metadata,
    isLoadingFile,
    isCountingRows,
    loadError,
    openFilePath,
    selectSqliteTable,
    clearLoadError,
  } = useDataset();

  const [sqlInput, setSqlInput] = useState("");
  const [appliedFilterSql, setAppliedFilterSql] = useState<string | null>(null);
  const [sorting, setSorting] = useState<SortingState>([]);
  const [columnVisibility, setColumnVisibility] =
    useState<ColumnVisibilityState>({});
  const [columnSizing, setColumnSizing] = useState<ColumnSizingState>({});
  const [isDrawerOpen, setIsDrawerOpen] = useState(true);
  const [drawerTab, setDrawerTab] = useState<InspectorTab>("schema");
  const [tooltip, setTooltip] = useState<HeaderTooltipState | null>(null);
  const [notice, setNotice] = useState<NoticeBanner | null>(null);
  const [focusColumnRequest, setFocusColumnRequest] =
    useState<FocusColumnRequest | null>(null);

  const focusSeqRef = useRef(0);
  const generation = metadata?.generation ?? 0;

  // Reset per-dataset view state whenever a new file or SQLite table loads.
  useEffect(() => {
    setSqlInput("");
    setAppliedFilterSql(null);
    setSorting([]);
    setColumnVisibility({});
    setColumnSizing({});
    setTooltip(null);
    setDrawerTab("schema");
  }, [generation]);

  const sorts = useMemo<SortSpec[]>(
    () =>
      sorting.map((item) => ({
        column: item.id,
        direction: item.desc ? "desc" : "asc",
      })),
    [sorting],
  );

  const {
    querySeq,
    cacheVersion,
    filteredRows,
    isFilteredCountExact,
    lastQueryTimeMs,
    queryError,
    isLoadingFirstPage,
    isLoadingAnyPage,
    hasFirstPageRendered,
    highestKnownRowCount,
    getRowAt,
    ensureRange,
    clearQueryError,
  } = usePageCache({
    generation,
    sorts,
    filterSql: appliedFilterSql,
    knownTotalRows: metadata?.totalRows ?? null,
  });

  const { profilesByColumn, isLoadingProfiles } = useColumnProfiles({
    generation,
    querySeq,
    filterSql: appliedFilterSql,
    hasFirstPageRendered,
  });

  const {
    selectedRowOffset,
    selectedColumn,
    detail,
    isLoadingDetail,
    detailError,
    selectRowCell,
  } = useRowDetail({
    generation,
    sorts,
    filterSql: appliedFilterSql,
  });

  const handleOpenFilePath = useCallback(
    (path: string) => {
      void openFilePath(path);
    },
    [openFilePath],
  );

  const handleMultiFileNotice = useCallback((message: string) => {
    setNotice({ kind: "info", message });
  }, []);

  const { isDraggingOver } = useDragDrop({
    onFileDropped: handleOpenFilePath,
    onMultiFileNotice: handleMultiFileNotice,
  });

  const { isExporting, triggerExport } = useExport({
    generation,
    fileName: metadata?.fileName ?? null,
    sorts,
    filterSql: appliedFilterSql,
    onNotice: setNotice,
  });

  const handleOpenFileDialog = useCallback(async () => {
    try {
      const selected = await pickOpenDatasetFile();
      if (selected) {
        await openFilePath(selected);
      }
    } catch (err) {
      setNotice({
        kind: "error",
        message: `File dialog failed: ${toErrorMessage(err)}`,
      });
    }
  }, [openFilePath]);

  const handleRunSql = useCallback(() => {
    if (generation <= 0) {
      return;
    }
    const trimmed = sqlInput.trim();
    clearQueryError();
    setAppliedFilterSql(trimmed.length > 0 ? trimmed : null);
  }, [generation, sqlInput, clearQueryError]);

  const handleClearSql = useCallback(() => {
    setSqlInput("");
    setAppliedFilterSql(null);
    clearQueryError();
  }, [clearQueryError]);

  const handleEscape = useCallback(() => {
    if (tooltip !== null) {
      setTooltip(null);
      return;
    }
    if (notice !== null) {
      setNotice(null);
      return;
    }
    if (isDrawerOpen) {
      setIsDrawerOpen(false);
      return;
    }
    if (
      appliedFilterSql !== null ||
      sqlInput.trim().length > 0 ||
      queryError !== null
    ) {
      handleClearSql();
    }
  }, [
    tooltip,
    notice,
    isDrawerOpen,
    appliedFilterSql,
    sqlInput,
    queryError,
    handleClearSql,
  ]);

  useKeyboardShortcuts({
    onOpenFile: () => {
      void handleOpenFileDialog();
    },
    onRunSql: handleRunSql,
    onEscape: handleEscape,
  });

  const handleSelectRowCell = useCallback(
    (
      rowOffset: number,
      columnName: string | null,
      openDetailDrawer = true,
    ) => {
      selectRowCell(rowOffset, columnName);
      if (openDetailDrawer && columnName !== null) {
        setIsDrawerOpen(true);
        setDrawerTab("detail");
      }
    },
    [selectRowCell],
  );

  const handleToggleColumnVisibility = useCallback((columnName: string) => {
    setColumnVisibility((prev) => ({
      ...prev,
      [columnName]: prev[columnName] === false,
    }));
  }, []);

  const handleSetAllColumnsVisible = useCallback(
    (visible: boolean) => {
      if (!metadata) return;
      const next: ColumnVisibilityState = {};
      for (const col of metadata.columns) {
        next[col.name] = visible;
      }
      setColumnVisibility(next);
    },
    [metadata],
  );

  const handleFocusColumn = useCallback((columnName: string) => {
    setColumnVisibility((prev) =>
      prev[columnName] === false ? { ...prev, [columnName]: true } : prev,
    );
    focusSeqRef.current += 1;
    setFocusColumnRequest({ columnName, seq: focusSeqRef.current });
  }, []);

  const handleTooltipBinUpdate = useCallback(
    (columnName: string, bin: HeaderBinHover | null) => {
      setTooltip((prev) => {
        if (!prev || prev.column.name !== columnName) {
          return prev;
        }
        return { ...prev, hoveredBin: bin };
      });
    },
    [],
  );

  const visibleColumnCount = useMemo(() => {
    if (!metadata) return 0;
    return metadata.columns.filter((c) => columnVisibility[c.name] !== false)
      .length;
  }, [metadata, columnVisibility]);

  return (
    <div className="app-shell">
      <TopCommandBar
        metadata={metadata}
        isLoadingFile={isLoadingFile}
        isExporting={isExporting}
        sqlInput={sqlInput}
        appliedFilterSql={appliedFilterSql}
        sqlError={queryError}
        loadError={loadError}
        notice={notice}
        isDrawerOpen={isDrawerOpen}
        visibleColumnCount={visibleColumnCount}
        onOpenFile={() => {
          void handleOpenFileDialog();
        }}
        onSelectSqliteTable={(tableName) => {
          void selectSqliteTable(tableName);
        }}
        onSqlInputChange={setSqlInput}
        onRunSql={handleRunSql}
        onClearSql={handleClearSql}
        onClearSqlError={clearQueryError}
        onClearLoadError={clearLoadError}
        onDismissNotice={() => setNotice(null)}
        onExport={() => {
          void triggerExport();
        }}
        onToggleDrawer={() => setIsDrawerOpen((open) => !open)}
      />

      <main className="workspace-body">
        <DataGrid
          metadata={metadata}
          isLoadingFile={isLoadingFile}
          isLoadingFirstPage={isLoadingFirstPage}
          queryError={queryError}
          filteredRows={filteredRows}
          highestKnownRowCount={highestKnownRowCount}
          cacheVersion={cacheVersion}
          appliedFilterSql={appliedFilterSql}
          sorting={sorting}
          columnVisibility={columnVisibility}
          columnSizing={columnSizing}
          profilesByColumn={profilesByColumn}
          isLoadingProfiles={isLoadingProfiles}
          selectedRowOffset={selectedRowOffset}
          selectedColumn={selectedColumn}
          focusColumnRequest={focusColumnRequest}
          getRowAt={getRowAt}
          ensureRange={ensureRange}
          onSortingChange={setSorting}
          onColumnVisibilityChange={setColumnVisibility}
          onColumnSizingChange={setColumnSizing}
          onSelectRowCell={handleSelectRowCell}
          onOpenFile={() => {
            void handleOpenFileDialog();
          }}
          onResetFilter={handleClearSql}
          onTooltipChange={setTooltip}
          onTooltipBinUpdate={handleTooltipBinUpdate}
        />

        <InspectorDrawer
          isOpen={isDrawerOpen}
          activeTab={drawerTab}
          columns={metadata?.columns ?? []}
          columnVisibility={columnVisibility}
          profilesByColumn={profilesByColumn}
          isLoadingProfiles={isLoadingProfiles}
          selectedRowOffset={selectedRowOffset}
          selectedColumn={selectedColumn}
          rowDetail={detail}
          isLoadingDetail={isLoadingDetail}
          detailError={detailError}
          onTabChange={setDrawerTab}
          onToggleColumnVisibility={handleToggleColumnVisibility}
          onSetAllColumnsVisible={handleSetAllColumnsVisible}
          onFocusColumn={handleFocusColumn}
        />
      </main>

      <StatusBar
        metadata={metadata}
        isCountingRows={isCountingRows}
        filteredRows={filteredRows}
        isFilteredCountExact={isFilteredCountExact}
        lastQueryTimeMs={lastQueryTimeMs}
        hasActiveFilter={appliedFilterSql !== null}
        isLoadingAnyPage={isLoadingAnyPage}
      />

      <ProfileTooltip tooltip={tooltip} />
      <DropOverlay visible={isDraggingOver} />
    </div>
  );
}
