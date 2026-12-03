import { useCallback, useEffect, useRef, useState } from "react";
import {
  getRowCount,
  loadFile,
  switchSqliteTable,
  toErrorMessage,
} from "../api/commands";
import type { DatasetMetadata } from "../types/contracts";

export interface UseDatasetResult {
  metadata: DatasetMetadata | null;
  isLoadingFile: boolean;
  isCountingRows: boolean;
  loadError: string | null;
  openFilePath: (path: string) => Promise<boolean>;
  selectSqliteTable: (tableName: string) => Promise<boolean>;
  clearLoadError: () => void;
}

export function useDataset(): UseDatasetResult {
  const [metadata, setMetadata] = useState<DatasetMetadata | null>(null);
  const [isLoadingFile, setIsLoadingFile] = useState(false);
  const [isCountingRows, setIsCountingRows] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const loadSeqRef = useRef(0);
  const activeGenRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const fetchExactRowCount = useCallback((generation: number) => {
    setIsCountingRows(true);
    void getRowCount(generation)
      .then((res) => {
        if (!mountedRef.current || res.generation !== activeGenRef.current) {
          return;
        }
        setMetadata((prev) => {
          if (!prev || prev.generation !== res.generation) {
            return prev;
          }
          return {
            ...prev,
            totalRows: res.totalRows,
            isRowCountExact: res.isRowCountExact,
          };
        });
        setIsCountingRows(false);
      })
      .catch(() => {
        if (!mountedRef.current || generation !== activeGenRef.current) {
          return;
        }
        setIsCountingRows(false);
      });
  }, []);

  const applyLoadedMetadata = useCallback(
    (result: DatasetMetadata) => {
      activeGenRef.current = result.generation;
      setMetadata(result);
      setLoadError(null);
      setIsLoadingFile(false);

      if (!result.isRowCountExact || result.totalRows === null) {
        fetchExactRowCount(result.generation);
      } else {
        setIsCountingRows(false);
      }
    },
    [fetchExactRowCount],
  );

  const openFilePath = useCallback(
    async (path: string): Promise<boolean> => {
      const seq = ++loadSeqRef.current;
      setIsLoadingFile(true);
      setLoadError(null);

      try {
        const result = await loadFile(path);
        if (!mountedRef.current || seq !== loadSeqRef.current) {
          return false;
        }
        applyLoadedMetadata(result);
        return true;
      } catch (err) {
        if (!mountedRef.current || seq !== loadSeqRef.current) {
          return false;
        }
        setIsLoadingFile(false);
        setLoadError(toErrorMessage(err));
        return false;
      }
    },
    [applyLoadedMetadata],
  );

  const selectSqliteTable = useCallback(
    async (tableName: string): Promise<boolean> => {
      const seq = ++loadSeqRef.current;
      setIsLoadingFile(true);
      setLoadError(null);

      try {
        const result = await switchSqliteTable(tableName);
        if (!mountedRef.current || seq !== loadSeqRef.current) {
          return false;
        }
        applyLoadedMetadata(result);
        return true;
      } catch (err) {
        if (!mountedRef.current || seq !== loadSeqRef.current) {
          return false;
        }
        setIsLoadingFile(false);
        setLoadError(toErrorMessage(err));
        return false;
      }
    },
    [applyLoadedMetadata],
  );

  const clearLoadError = useCallback(() => {
    setLoadError(null);
  }, []);

  return {
    metadata,
    isLoadingFile,
    isCountingRows,
    loadError,
    openFilePath,
    selectSqliteTable,
    clearLoadError,
  };
}
