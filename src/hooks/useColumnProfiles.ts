import { useEffect, useRef, useState } from "react";
import { computeColumnProfiles, toErrorMessage } from "../api/commands";
import type { ColumnProfile } from "../types/contracts";

export interface UseColumnProfilesParams {
  generation: number;
  querySeq: number;
  filterSql: string | null;
  hasFirstPageRendered: boolean;
}

export interface UseColumnProfilesResult {
  profilesByColumn: ReadonlyMap<string, ColumnProfile>;
  isLoadingProfiles: boolean;
  profileError: string | null;
}

const DEFAULT_HISTOGRAM_BINS = 16;

export function useColumnProfiles({
  generation,
  querySeq,
  filterSql,
  hasFirstPageRendered,
}: UseColumnProfilesParams): UseColumnProfilesResult {
  const [profilesByColumn, setProfilesByColumn] = useState<
    ReadonlyMap<string, ColumnProfile>
  >(() => new Map());
  const [isLoadingProfiles, setIsLoadingProfiles] = useState(false);
  const [profileError, setProfileError] = useState<string | null>(null);

  const activeGenRef = useRef(generation);
  const activeSeqRef = useRef(0);
  const mountedRef = useRef(true);

  activeGenRef.current = generation;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    setProfilesByColumn(new Map());
    setProfileError(null);
    setIsLoadingProfiles(false);
  }, [generation, filterSql]);

  useEffect(() => {
    if (generation <= 0 || !hasFirstPageRendered) {
      return;
    }

    const requestSeq = activeSeqRef.current + 1;
    activeSeqRef.current = requestSeq;

    // Defer profiling until after the browser paints the first grid page.
    let cancelled = false;
    const rafId = window.requestAnimationFrame(() => {
      if (cancelled || !mountedRef.current) {
        return;
      }
      setIsLoadingProfiles(true);
      setProfileError(null);

      void computeColumnProfiles({
        generation,
        bins: DEFAULT_HISTOGRAM_BINS,
        filterSql,
      })
        .then((res) => {
          if (
            cancelled ||
            !mountedRef.current ||
            res.generation !== activeGenRef.current ||
            requestSeq !== activeSeqRef.current
          ) {
            return;
          }
          const nextMap = new Map<string, ColumnProfile>();
          for (const profile of res.profiles) {
            nextMap.set(profile.column, profile);
          }
          setProfilesByColumn(nextMap);
          setIsLoadingProfiles(false);
        })
        .catch((err) => {
          if (
            cancelled ||
            !mountedRef.current ||
            generation !== activeGenRef.current ||
            requestSeq !== activeSeqRef.current
          ) {
            return;
          }
          setIsLoadingProfiles(false);
          setProfileError(toErrorMessage(err));
        });
    });

    return () => {
      cancelled = true;
      window.cancelAnimationFrame(rafId);
    };
  }, [generation, querySeq, filterSql, hasFirstPageRendered]);

  return {
    profilesByColumn,
    isLoadingProfiles,
    profileError,
  };
}
