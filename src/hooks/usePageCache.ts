import { useCallback, useEffect, useRef, useState } from "react";
import { queryPage, toErrorMessage } from "../api/commands";
import type { PageResult, PageRow, SortSpec } from "../types/contracts";

export const PAGE_SIZE = 200;
const MAX_CACHED_PAGES = 48;

export interface UsePageCacheParams {
  generation: number;
  sorts: SortSpec[];
  filterSql: string | null;
  knownTotalRows: number | null;
}

export interface UsePageCacheResult {
  querySeq: number;
  cacheVersion: number;
  filteredRows: number | null;
  isFilteredCountExact: boolean;
  lastQueryTimeMs: number | null;
  queryError: string | null;
  isLoadingFirstPage: boolean;
  isLoadingAnyPage: boolean;
  hasFirstPageRendered: boolean;
  highestKnownRowCount: number;
  getRowAt: (rowOffset: number) => PageRow | null;
  ensureRange: (startRow: number, endRow: number) => void;
  clearQueryError: () => void;
}

export function usePageCache({
  generation,
  sorts,
  filterSql,
  knownTotalRows,
}: UsePageCacheParams): UsePageCacheResult {
  const [cacheVersion, setCacheVersion] = useState(0);
  const [querySeq, setQuerySeq] = useState(0);
  const [filteredRows, setFilteredRows] = useState<number | null>(null);
  const [isFilteredCountExact, setIsFilteredCountExact] = useState(false);
  const [lastQueryTimeMs, setLastQueryTimeMs] = useState<number | null>(null);
  const [queryError, setQueryError] = useState<string | null>(null);
  const [isLoadingFirstPage, setIsLoadingFirstPage] = useState(false);
  const [isLoadingAnyPage, setIsLoadingAnyPage] = useState(false);
  const [hasFirstPageRendered, setHasFirstPageRendered] = useState(false);
  const [highestKnownRowCount, setHighestKnownRowCount] = useState(0);

  const mountedRef = useRef(true);
  const pagesRef = useRef<Map<number, PageResult>>(new Map());
  const inFlightRef = useRef<Set<number>>(new Set());
  const activeGenRef = useRef(generation);
  const activeSeqRef = useRef(0);
  const activeSortsRef = useRef(sorts);
  const activeFilterRef = useRef(filterSql);
  const knownFilteredRowsRef = useRef<number | null>(null);
  const knownTotalRowsRef = useRef<number | null>(knownTotalRows);

  activeGenRef.current = generation;
  activeSortsRef.current = sorts;
  activeFilterRef.current = filterSql;
  knownTotalRowsRef.current = knownTotalRows;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const fetchPage = useCallback((pageIndex: number, expectedGen: number, expectedSeq: number) => {
    if (expectedGen <= 0 || pageIndex < 0) {
      return;
    }
    if (pagesRef.current.has(pageIndex) || inFlightRef.current.has(pageIndex)) {
      return;
    }

    const upperBound = knownFilteredRowsRef.current ?? knownTotalRowsRef.current;
    if (upperBound !== null && pageIndex * PAGE_SIZE >= upperBound && pageIndex > 0) {
      return;
    }

    inFlightRef.current.add(pageIndex);
    setIsLoadingAnyPage(true);

    void queryPage({
      generation: expectedGen,
      offset: pageIndex * PAGE_SIZE,
      limit: PAGE_SIZE,
      sorts: activeSortsRef.current,
      filterSql: activeFilterRef.current,
    })
      .then((res) => {
        if (
          !mountedRef.current ||
          res.generation !== activeGenRef.current ||
          expectedSeq !== activeSeqRef.current
        ) {
          return;
        }

        inFlightRef.current.delete(pageIndex);
        pagesRef.current.set(pageIndex, res);
        while (pagesRef.current.size > MAX_CACHED_PAGES) {
          const oldestKey = pagesRef.current.keys().next().value;
          if (oldestKey === undefined) {
            break;
          }
          pagesRef.current.delete(oldestKey);
        }

        if (res.filteredRows !== null) {
          knownFilteredRowsRef.current = res.filteredRows;
          setFilteredRows(res.filteredRows);
          setIsFilteredCountExact(res.isFilteredCountExact);
        }

        const pageEndCount = res.offset + res.rows.length;
        setHighestKnownRowCount((prev) => Math.max(prev, pageEndCount));
        setLastQueryTimeMs(res.queryTimeMs);
        setQueryError(null);
        setIsLoadingAnyPage(inFlightRef.current.size > 0);
        if (pageIndex === 0) {
          setIsLoadingFirstPage(false);
          setHasFirstPageRendered(true);
        }
        setCacheVersion((v) => v + 1);
      })
      .catch((err) => {
        if (
          !mountedRef.current ||
          expectedGen !== activeGenRef.current ||
          expectedSeq !== activeSeqRef.current
        ) {
          return;
        }
        inFlightRef.current.delete(pageIndex);
        setIsLoadingAnyPage(inFlightRef.current.size > 0);
        if (pageIndex === 0) {
          setIsLoadingFirstPage(false);
          setHasFirstPageRendered(true);
        }
        setQueryError(toErrorMessage(err));
      });
  }, []);

  useEffect(() => {
    const nextSeq = activeSeqRef.current + 1;
    activeSeqRef.current = nextSeq;
    setQuerySeq(nextSeq);

    pagesRef.current.clear();
    inFlightRef.current.clear();
    knownFilteredRowsRef.current = null;
    setFilteredRows(null);
    setIsFilteredCountExact(false);
    setLastQueryTimeMs(null);
    setQueryError(null);
    setHasFirstPageRendered(false);
    setHighestKnownRowCount(0);
    setIsLoadingAnyPage(false);
    setCacheVersion((v) => v + 1);

    if (generation <= 0) {
      setIsLoadingFirstPage(false);
      return;
    }

    setIsLoadingFirstPage(true);
    fetchPage(0, generation, nextSeq);
  }, [generation, sorts, filterSql, fetchPage]);

  const ensureRange = useCallback(
    (startRow: number, endRow: number) => {
      if (activeGenRef.current <= 0) {
        return;
      }
      const gen = activeGenRef.current;
      const seq = activeSeqRef.current;
      const firstPage = Math.max(0, Math.floor(startRow / PAGE_SIZE));
      const lastPage = Math.max(firstPage, Math.floor(Math.max(0, endRow) / PAGE_SIZE));

      for (let p = firstPage; p <= lastPage; p += 1) {
        const cached = pagesRef.current.get(p);
        if (cached) {
          // Refresh LRU order on cache hit
          pagesRef.current.delete(p);
          pagesRef.current.set(p, cached);
        } else {
          fetchPage(p, gen, seq);
        }
      }

      // Prefetch adjacent pages in both directions
      fetchPage(lastPage + 1, gen, seq);
      if (firstPage > 0) {
        fetchPage(firstPage - 1, gen, seq);
      }
    },
    [fetchPage],
  );

  const getRowAt = useCallback((rowOffset: number): PageRow | null => {
    if (rowOffset < 0) {
      return null;
    }
    const pageIndex = Math.floor(rowOffset / PAGE_SIZE);
    const page = pagesRef.current.get(pageIndex);
    if (!page) {
      return null;
    }
    const localIdx = rowOffset - page.offset;
    if (localIdx < 0 || localIdx >= page.rows.length) {
      return null;
    }
    return page.rows[localIdx] ?? null;
  }, []);

  const clearQueryError = useCallback(() => {
    setQueryError(null);
  }, []);

  return {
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
  };
}
