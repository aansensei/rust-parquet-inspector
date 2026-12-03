import { useCallback, useEffect, useRef, useState } from "react";
import { getRowDetail, toErrorMessage } from "../api/commands";
import type { RowDetailResult, SortSpec } from "../types/contracts";

export interface UseRowDetailParams {
  generation: number;
  sorts: SortSpec[];
  filterSql: string | null;
}

export interface UseRowDetailResult {
  selectedRowOffset: number | null;
  selectedColumn: string | null;
  detail: RowDetailResult | null;
  isLoadingDetail: boolean;
  detailError: string | null;
  selectRowCell: (rowOffset: number, columnName: string | null) => void;
  clearSelection: () => void;
}

export function useRowDetail({
  generation,
  sorts,
  filterSql,
}: UseRowDetailParams): UseRowDetailResult {
  const [selectedRowOffset, setSelectedRowOffset] = useState<number | null>(
    null,
  );
  const [selectedColumn, setSelectedColumn] = useState<string | null>(null);
  const [detail, setDetail] = useState<RowDetailResult | null>(null);
  const [isLoadingDetail, setIsLoadingDetail] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const activeGenRef = useRef(generation);
  const detailSeqRef = useRef(0);
  const sortsRef = useRef(sorts);
  const filterRef = useRef(filterSql);

  activeGenRef.current = generation;
  sortsRef.current = sorts;
  filterRef.current = filterSql;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    detailSeqRef.current += 1;
    setSelectedRowOffset(null);
    setSelectedColumn(null);
    setDetail(null);
    setIsLoadingDetail(false);
    setDetailError(null);
  }, [generation, sorts, filterSql]);

  const selectRowCell = useCallback(
    (rowOffset: number, columnName: string | null) => {
      const gen = activeGenRef.current;
      if (gen <= 0 || rowOffset < 0) {
        return;
      }

      const reqSeq = ++detailSeqRef.current;
      setSelectedRowOffset(rowOffset);
      setSelectedColumn(columnName);
      setIsLoadingDetail(true);
      setDetailError(null);

      void getRowDetail({
        generation: gen,
        rowOffset,
        sorts: sortsRef.current,
        filterSql: filterRef.current,
      })
        .then((res) => {
          if (
            !mountedRef.current ||
            res.generation !== activeGenRef.current ||
            reqSeq !== detailSeqRef.current
          ) {
            return;
          }
          setDetail(res);
          setIsLoadingDetail(false);
        })
        .catch((err) => {
          if (
            !mountedRef.current ||
            gen !== activeGenRef.current ||
            reqSeq !== detailSeqRef.current
          ) {
            return;
          }
          setIsLoadingDetail(false);
          setDetailError(toErrorMessage(err));
        });
    },
    [],
  );

  const clearSelection = useCallback(() => {
    detailSeqRef.current += 1;
    setSelectedRowOffset(null);
    setSelectedColumn(null);
    setDetail(null);
    setIsLoadingDetail(false);
    setDetailError(null);
  }, []);

  return {
    selectedRowOffset,
    selectedColumn,
    detail,
    isLoadingDetail,
    detailError,
    selectRowCell,
    clearSelection,
  };
}
