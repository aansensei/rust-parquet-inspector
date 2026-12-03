import { useCallback, useEffect, useRef, useState } from "react";
import type { RefObject } from "react";

const MAX_DOM_SCROLL_HEIGHT = 10_000_000;
const WINDOW_OVERSCAN = 20;

export interface UseScaledGridScrollParams {
  scrollContainerRef: RefObject<HTMLDivElement | null>;
  totalRowCount: number;
  rowHeight: number;
  headerHeight: number;
  ensureRange: (startRow: number, endRow: number) => void;
  resetKey: string;
}

export interface UseScaledGridScrollResult {
  domTotalHeight: number;
  domScrollTop: number;
  logicalScrollTop: number;
  isScaled: boolean;
  windowStart: number;
  windowEnd: number;
  firstVisibleRow: number;
  bodyViewportHeight: number;
  scrollToRow: (rowIndex: number, align?: "nearest" | "top") => void;
  subscribeVirtualizerOffset: (
    cb: (offset: number, isScrolling: boolean) => void,
  ) => () => void;
}

function clamp(value: number, min: number, max: number): number {
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

export function useScaledGridScroll({
  scrollContainerRef,
  totalRowCount,
  rowHeight,
  headerHeight,
  ensureRange,
  resetKey,
}: UseScaledGridScrollParams): UseScaledGridScrollResult {
  const [viewportHeight, setViewportHeight] = useState(600);
  const [domScrollTop, setDomScrollTop] = useState(0);
  const [logicalScrollTop, setLogicalScrollTop] = useState(0);

  const logicalTotalHeight = totalRowCount * rowHeight;
  const domTotalHeight = Math.min(logicalTotalHeight, MAX_DOM_SCROLL_HEIGHT);
  const isScaled = logicalTotalHeight > MAX_DOM_SCROLL_HEIGHT;
  const bodyViewportHeight = Math.max(rowHeight, viewportHeight - headerHeight);
  const maxDomScroll = Math.max(0, domTotalHeight - bodyViewportHeight);
  const maxLogicalScroll = Math.max(0, logicalTotalHeight - bodyViewportHeight);

  const metricsRef = useRef({
    isScaled,
    maxDomScroll,
    maxLogicalScroll,
    bodyViewportHeight,
    rowHeight,
  });
  metricsRef.current = {
    isScaled,
    maxDomScroll,
    maxLogicalScroll,
    bodyViewportHeight,
    rowHeight,
  };

  const logicalScrollTopRef = useRef(logicalScrollTop);
  logicalScrollTopRef.current = logicalScrollTop;

  const expectedDomScrollTopRef = useRef<number | null>(null);
  const virtualizerCbRef = useRef<
    ((offset: number, isScrolling: boolean) => void) | null
  >(null);

  // Reset scroll to top when dataset or query changes.
  useEffect(() => {
    const el = scrollContainerRef.current;
    logicalScrollTopRef.current = 0;
    expectedDomScrollTopRef.current = 0;
    setDomScrollTop(0);
    setLogicalScrollTop(0);
    if (el) {
      el.scrollTop = 0;
    }
  }, [resetKey, scrollContainerRef]);

  // Clamp scroll offset if filtered row count shrinks below current scroll position.
  useEffect(() => {
    if (logicalScrollTopRef.current > maxLogicalScroll) {
      const clampedLogical = maxLogicalScroll;
      const targetDom = isScaled
        ? maxLogicalScroll > 0
          ? (clampedLogical / maxLogicalScroll) * maxDomScroll
          : 0
        : clampedLogical;
      logicalScrollTopRef.current = clampedLogical;
      expectedDomScrollTopRef.current = Math.round(targetDom);
      setLogicalScrollTop(clampedLogical);
      setDomScrollTop(targetDom);
      const el = scrollContainerRef.current;
      if (el) {
        el.scrollTop = targetDom;
      }
    }
  }, [maxLogicalScroll, maxDomScroll, isScaled, scrollContainerRef]);

  useEffect(() => {
    const el = scrollContainerRef.current;
    if (!el) {
      return;
    }

    const updateSize = () => {
      setViewportHeight(el.clientHeight);
    };
    updateSize();

    const observer = new ResizeObserver(() => {
      updateSize();
    });
    observer.observe(el);

    const handleScroll = () => {
      const currentDom = el.scrollTop;
      const expected = expectedDomScrollTopRef.current;
      if (expected !== null && Math.abs(currentDom - expected) <= 2) {
        expectedDomScrollTopRef.current = null;
        return;
      }
      expectedDomScrollTopRef.current = null;

      const m = metricsRef.current;
      const nextLogical = m.isScaled
        ? m.maxDomScroll > 0
          ? (currentDom / m.maxDomScroll) * m.maxLogicalScroll
          : 0
        : clamp(currentDom, 0, m.maxLogicalScroll);

      logicalScrollTopRef.current = nextLogical;
      setDomScrollTop(currentDom);
      setLogicalScrollTop(nextLogical);
    };

    const handleWheel = (event: WheelEvent) => {
      const m = metricsRef.current;
      if (!m.isScaled || event.deltaY === 0) {
        return;
      }

      let deltaPx = event.deltaY;
      if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) {
        deltaPx *= m.rowHeight;
      } else if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) {
        deltaPx *= m.bodyViewportHeight;
      }

      const prevLogical = logicalScrollTopRef.current;
      const nextLogical = clamp(prevLogical + deltaPx, 0, m.maxLogicalScroll);
      if (nextLogical === prevLogical) {
        return;
      }

      event.preventDefault();
      const targetDom =
        m.maxLogicalScroll > 0
          ? (nextLogical / m.maxLogicalScroll) * m.maxDomScroll
          : 0;

      logicalScrollTopRef.current = nextLogical;
      expectedDomScrollTopRef.current = Math.round(targetDom);
      el.scrollTop = targetDom;
      setDomScrollTop(targetDom);
      setLogicalScrollTop(nextLogical);
    };

    el.addEventListener("scroll", handleScroll, { passive: true });
    el.addEventListener("wheel", handleWheel, { passive: false });

    return () => {
      observer.disconnect();
      el.removeEventListener("scroll", handleScroll);
      el.removeEventListener("wheel", handleWheel);
    };
  }, [scrollContainerRef]);

  const firstVisibleRow =
    totalRowCount === 0
      ? 0
      : clamp(Math.floor(logicalScrollTop / rowHeight), 0, totalRowCount - 1);
  const visibleRowCount = Math.ceil(bodyViewportHeight / rowHeight) + 2;
  const windowStart = Math.max(0, firstVisibleRow - WINDOW_OVERSCAN);
  const windowEnd = Math.min(
    totalRowCount,
    firstVisibleRow + visibleRowCount + WINDOW_OVERSCAN,
  );

  // Notify virtualizer whenever the offset inside the sliding window changes.
  useEffect(() => {
    const localOffset = Math.max(0, logicalScrollTop - windowStart * rowHeight);
    virtualizerCbRef.current?.(localOffset, false);
  }, [logicalScrollTop, windowStart, rowHeight]);

  // Fetch visible pages + adjacent prefetch pages.
  useEffect(() => {
    if (totalRowCount <= 0 || windowEnd <= windowStart) {
      return;
    }
    ensureRange(windowStart, windowEnd - 1);
  }, [totalRowCount, windowStart, windowEnd, ensureRange]);

  const scrollToRow = useCallback(
    (rowIndex: number, align: "nearest" | "top" = "nearest") => {
      if (totalRowCount <= 0) {
        return;
      }
      const clampedIndex = clamp(rowIndex, 0, totalRowCount - 1);
      const rowTop = clampedIndex * rowHeight;
      const rowBottom = rowTop + rowHeight;
      const currentTop = logicalScrollTopRef.current;

      let nextLogical = currentTop;
      if (align === "top") {
        nextLogical = clamp(rowTop, 0, maxLogicalScroll);
      } else if (rowTop < currentTop) {
        nextLogical = clamp(rowTop, 0, maxLogicalScroll);
      } else if (rowBottom > currentTop + bodyViewportHeight) {
        nextLogical = clamp(
          rowBottom - bodyViewportHeight,
          0,
          maxLogicalScroll,
        );
      } else {
        return;
      }

      const targetDom = isScaled
        ? maxLogicalScroll > 0
          ? (nextLogical / maxLogicalScroll) * maxDomScroll
          : 0
        : nextLogical;

      logicalScrollTopRef.current = nextLogical;
      expectedDomScrollTopRef.current = Math.round(targetDom);
      setLogicalScrollTop(nextLogical);
      setDomScrollTop(targetDom);

      const el = scrollContainerRef.current;
      if (el) {
        el.scrollTop = targetDom;
      }
    },
    [
      totalRowCount,
      rowHeight,
      maxLogicalScroll,
      maxDomScroll,
      bodyViewportHeight,
      isScaled,
      scrollContainerRef,
    ],
  );

  const windowStartRef = useRef(windowStart);
  windowStartRef.current = windowStart;

  const subscribeVirtualizerOffset = useCallback(
    (cb: (offset: number, isScrolling: boolean) => void) => {
      virtualizerCbRef.current = cb;
      const initialLocal = Math.max(
        0,
        logicalScrollTopRef.current - windowStartRef.current * rowHeight,
      );
      cb(initialLocal, false);
      return () => {
        if (virtualizerCbRef.current === cb) {
          virtualizerCbRef.current = null;
        }
      };
    },
    [rowHeight],
  );

  return {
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
  };
}
