import type { HeaderTooltipState } from "../types/grid";
import {
  formatCellValueBrief,
  formatInteger,
  formatNumberCompact,
} from "../utils/format";

interface ProfileTooltipProps {
  tooltip: HeaderTooltipState | null;
}

export function ProfileTooltip({ tooltip }: ProfileTooltipProps) {
  if (!tooltip) {
    return null;
  }

  const { column, profile, isLoading, anchorRect, hoveredBin } = tooltip;
  const tooltipWidth = 264;
  const left = Math.max(
    8,
    Math.min(anchorRect.left, window.innerWidth - tooltipWidth - 8),
  );
  const top = Math.min(anchorRect.bottom + 4, window.innerHeight - 220);

  const nullPct =
    profile && profile.totalCount > 0
      ? ((profile.nullCount / profile.totalCount) * 100).toFixed(1)
      : "0.0";

  const uniqueDisplay = (() => {
    if (!profile) return "--";
    if (profile.distinctCount === null) return "--";
    const formatted = formatInteger(profile.distinctCount);
    return profile.isDistinctApprox ? `${formatted} (Approx)` : formatted;
  })();

  const binRangeText = (() => {
    if (!hoveredBin) return null;
    if (hoveredBin.rangeMin !== null && hoveredBin.rangeMax !== null) {
      return `[${formatNumberCompact(hoveredBin.rangeMin)}, ${formatNumberCompact(hoveredBin.rangeMax)}]`;
    }
    return hoveredBin.label;
  })();

  return (
    <div
      className="profile-tooltip"
      role="tooltip"
      style={{ left: `${left}px`, top: `${top}px`, width: `${tooltipWidth}px` }}
    >
      <div className="tooltip-title">
        <span>{column.name}</span>
        <span className="type-badge">{column.rawArrowType}</span>
      </div>

      {!profile ? (
        <div className="tooltip-label">
          {isLoading
            ? "Computing column profile..."
            : "Column profile unavailable"}
        </div>
      ) : (
        <>
          <div className="tooltip-grid">
            <span className="tooltip-label">Min</span>
            <span className="tooltip-val">
              {profile.min ? formatCellValueBrief(profile.min) : "--"}
            </span>

            <span className="tooltip-label">Max</span>
            <span className="tooltip-val">
              {profile.max ? formatCellValueBrief(profile.max) : "--"}
            </span>

            <span className="tooltip-label">Mean</span>
            <span className="tooltip-val">
              {profile.mean !== null ? formatNumberCompact(profile.mean) : "--"}
            </span>

            <span className="tooltip-label">Unique</span>
            <span className="tooltip-val">{uniqueDisplay}</span>

            <span className="tooltip-label">Null %</span>
            <span className="tooltip-val">
              {nullPct}% ({formatInteger(profile.nullCount)})
            </span>

            {profile.nanCount !== null && profile.nanCount > 0 ? (
              <>
                <span className="tooltip-label">NaN</span>
                <span className="tooltip-val">
                  {formatInteger(profile.nanCount)}
                </span>
              </>
            ) : null}

            {profile.infCount !== null && profile.infCount > 0 ? (
              <>
                <span className="tooltip-label">Inf / -Inf</span>
                <span className="tooltip-val">
                  {formatInteger(profile.infCount)}
                </span>
              </>
            ) : null}
          </div>

          {hoveredBin ? (
            <div className="tooltip-bin-box">
              <div>Bin: {binRangeText}</div>
              <div>Count: {formatInteger(hoveredBin.count)}</div>
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}
