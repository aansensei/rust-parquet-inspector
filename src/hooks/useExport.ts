import { useCallback, useEffect, useRef, useState } from "react";
import { exportFiltered, toErrorMessage } from "../api/commands";
import { pickSaveExportFile } from "../api/dialogs";
import type { SortSpec } from "../types/contracts";
import type { NoticeBanner } from "../types/grid";
import {
  formatBytes,
  formatDurationMs,
  formatInteger,
  getFileStem,
  inferExportFormatFromPath,
} from "../utils/format";

export interface UseExportParams {
  generation: number;
  fileName: string | null;
  sorts: SortSpec[];
  filterSql: string | null;
  onNotice: (notice: NoticeBanner) => void;
}

export interface UseExportResult {
  isExporting: boolean;
  triggerExport: () => Promise<void>;
}

export function useExport({
  generation,
  fileName,
  sorts,
  filterSql,
  onNotice,
}: UseExportParams): UseExportResult {
  const [isExporting, setIsExporting] = useState(false);
  const mountedRef = useRef(true);
  const activeGenRef = useRef(generation);
  activeGenRef.current = generation;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const triggerExport = useCallback(async () => {
    if (generation <= 0 || !fileName || isExporting) {
      return;
    }

    const stem = getFileStem(fileName);
    let outputPath: string | null = null;
    try {
      outputPath = await pickSaveExportFile(stem);
    } catch (err) {
      if (mountedRef.current) {
        onNotice({
          kind: "error",
          message: `Export dialog failed: ${toErrorMessage(err)}`,
        });
      }
      return;
    }

    if (!outputPath || !mountedRef.current) {
      return;
    }

    const format = inferExportFormatFromPath(outputPath);
    if (!format) {
      onNotice({
        kind: "error",
        message:
          "Unsupported export extension. Choose .parquet, .csv, .json, or .ndjson.",
      });
      return;
    }

    setIsExporting(true);
    try {
      const result = await exportFiltered({
        generation,
        outputPath,
        format,
        sorts,
        filterSql,
      });
      if (!mountedRef.current || result.generation !== activeGenRef.current) {
        return;
      }
      setIsExporting(false);
      onNotice({
        kind: "success",
        message: `Exported ${formatInteger(result.rowsExported)} rows (${formatBytes(result.bytesWritten)}) in ${formatDurationMs(result.exportTimeMs)}`,
      });
    } catch (err) {
      if (!mountedRef.current) {
        return;
      }
      setIsExporting(false);
      onNotice({
        kind: "error",
        message: toErrorMessage(err),
      });
    }
  }, [generation, fileName, isExporting, sorts, filterSql, onNotice]);

  return {
    isExporting,
    triggerExport,
  };
}
