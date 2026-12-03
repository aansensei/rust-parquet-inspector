import type { MouseEvent } from "react";
import { useRef } from "react";
import type { ColumnProfile, ColumnSchema, SortDirection } from "../types/contracts";
import type { HeaderBinHover, HeaderTooltipState } from "../types/grid";
import { formatInteger, formatTypeBadge } from "../utils/format";
import { SparklineHistogram } from "./SparklineHistogram";

interface ColumnHeaderCellProps {
  column: ColumnSchema;
  profile: ColumnProfile | null;
  isLoadingProfiles: boolean;
  sortDirection: SortDirection | null;
  width: number;
  isResizing: boolean;
  onToggleSort: (event: MouseEvent<HTMLButtonElement>) => void;
  onResizeMouseDown: (event: unknown) => void;
  onResizeTouchStart: (event: unknown) => void;
  onResizeDoubleClick: () => void;
  onTooltipChange: (tooltip: HeaderTooltipState | null) => void;
  onTooltipBinUpdate: (columnName: string, bin: HeaderBinHover | null) => void;
}

function getTypeBadgeClass(canonicalType: ColumnSchema["canonicalType"]): string {
  switch (canonicalType) {
    case "INT64":
      return "type-badge t-int64";
    case "FLOAT64":
      return "type-badge t-float64";
    case "TIMESTAMP":
      return "type-badge t-timestamp";
    case "BOOL":
      return "type-badge t-bool";
    case "UTF8":
    case "OTHER":
      return "type-badge";
  }
}

export function ColumnHeaderCell({
  column,
  profile,
  isLoadingProfiles,
  sortDirection,
  width,
  isResizing,
  onToggleSort,
  onResizeMouseDown,
  onResizeTouchStart,
  onResizeDoubleClick,
  onTooltipChange,
  onTooltipBinUpdate,
}: ColumnHeaderCellProps) {
  const tier2Ref = useRef<HTMLDivElement | null>(null);

  const totalCount = profile?.totalCount ?? 0;
  const nullCount = profile?.nullCount ?? 0;
  const nonNullPct =
    totalCount > 0
      ? Math.max(0, Math.min(100, ((totalCount - nullCount) / totalCount) * 100))
      : 100;
  const nullPct = 100 - nonNullPct;

  const openTooltip = () => {
    const el = tier2Ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    onTooltipChange({
      column,
      profile,
      isLoading: isLoadingProfiles,
      anchorRect: {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
      },
      hoveredBin: null,
    });
  };

  const closeTooltip = () => {
    onTooltipChange(null);
  };

  const captionText = (() => {
    if (!profile) {
      return isLoadingProfiles ? "profiling..." : "--";
    }
    if (profile.distinctCount !== null) {
      const prefix = profile.isDistinctApprox ? "~" : "";
      return `${prefix}${formatInteger(profile.distinctCount)} uniq`;
    }
    return `${nullPct.toFixed(0)}% null`;
  })();

  return (
    <th
      className="grid-th"
      style={{ width: `${width}px` }}
      aria-sort={
        sortDirection === "asc"
          ? "ascending"
          : sortDirection === "desc"
            ? "descending"
            : "none"
      }
    >
      {/* Tier 1: Column name + Sort button + Type badge */}
      <div className="grid-th-tier1">
        <button
          type="button"
          className="col-sort-btn"
          onClick={onToggleSort}
          title={`${column.name} (${column.rawArrowType}) - click to sort`}
        >
          <span className="col-name">{column.name}</span>
          {sortDirection ? (
            <span className="sort-indicator">
              {sortDirection === "asc" ? "^" : "v"}
            </span>
          ) : null}
        </button>
        <span className={getTypeBadgeClass(column.canonicalType)}>
          {formatTypeBadge(column.canonicalType, column.rawArrowType)}
        </span>
      </div>

      {/* Tier 2: Mini SVG Histogram / Bar Sparkline */}
      <div
        ref={tier2Ref}
        className="grid-th-tier2"
        tabIndex={0}
        aria-label={`${column.name} distribution profile`}
        onMouseEnter={openTooltip}
        onMouseLeave={closeTooltip}
        onFocus={openTooltip}
        onBlur={closeTooltip}
      >
        <SparklineHistogram
          profile={profile}
          isLoading={isLoadingProfiles}
          onHoverBin={(bin) => onTooltipBinUpdate(column.name, bin)}
        />
        <div className="sparkline-caption">{captionText}</div>
      </div>

      {/* Tier 3: 2px Non-Null (cyan) vs Null (rose) bar */}
      <div className="grid-th-tier3">
        <div
          className="null-bar-track"
          title={
            profile
              ? `Non-null: ${nonNullPct.toFixed(1)}% | Null: ${nullPct.toFixed(1)}%`
              : "Null ratio"
          }
        >
          <div
            className="null-bar-nonnull"
            style={{ width: `${nonNullPct}%` }}
          />
          <div className="null-bar-null" style={{ width: `${nullPct}%` }} />
        </div>
      </div>

      <div
        className={`col-resizer${isResizing ? " is-resizing" : ""}`}
        onMouseDown={onResizeMouseDown}
        onTouchStart={onResizeTouchStart}
        onDoubleClick={onResizeDoubleClick}
        role="separator"
        aria-orientation="vertical"
        aria-label={`Resize ${column.name} column`}
      />
    </th>
  );
}
