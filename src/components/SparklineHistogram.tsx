import type { ColumnProfile } from "../types/contracts";
import type { HeaderBinHover } from "../types/grid";
import { formatInteger } from "../utils/format";

interface SparklineHistogramProps {
  profile: ColumnProfile | null;
  isLoading: boolean;
  onHoverBin: (bin: HeaderBinHover | null) => void;
}

interface NormalizedBar {
  label: string;
  count: number;
  normalized: number;
  rangeMin: number | null;
  rangeMax: number | null;
}

function buildBars(profile: ColumnProfile): NormalizedBar[] {
  if (profile.histogram.length > 0) {
    return profile.histogram.map((bin) => ({
      label: bin.label,
      count: bin.count,
      normalized: bin.normalized,
      rangeMin: bin.rangeMin,
      rangeMax: bin.rangeMax,
    }));
  }

  if (profile.topValues.length > 0) {
    const maxCount = Math.max(
      1,
      ...profile.topValues.map((entry) => entry.count),
    );
    return profile.topValues.slice(0, 16).map((entry) => ({
      label: entry.label || '""',
      count: entry.count,
      normalized: entry.count / maxCount,
      rangeMin: null,
      rangeMax: null,
    }));
  }

  return [];
}

export function SparklineHistogram({
  profile,
  isLoading,
  onHoverBin,
}: SparklineHistogramProps) {
  if (!profile) {
    return (
      <svg
        className="sparkline-svg"
        viewBox="0 0 120 22"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <line
          x1="0"
          y1="21"
          x2="120"
          y2="21"
          stroke={isLoading ? "#334155" : "#1e293b"}
          strokeWidth="1"
          strokeDasharray={isLoading ? "3 3" : undefined}
        />
      </svg>
    );
  }

  const bars = buildBars(profile);
  if (bars.length === 0) {
    return (
      <svg
        className="sparkline-svg"
        viewBox="0 0 120 22"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <line
          x1="0"
          y1="21"
          x2="120"
          y2="21"
          stroke="#1e293b"
          strokeWidth="1"
        />
      </svg>
    );
  }

  const viewWidth = 120;
  const viewHeight = 22;
  const barSlot = viewWidth / bars.length;
  const gap = Math.min(1.2, barSlot * 0.18);
  const barWidth = Math.max(1, barSlot - gap);

  return (
    <svg
      className="sparkline-svg"
      viewBox={`0 0 ${viewWidth} ${viewHeight}`}
      preserveAspectRatio="none"
      onMouseLeave={() => onHoverBin(null)}
    >
      {bars.map((bar, index) => {
        const clampedNorm = Math.max(0, Math.min(1, bar.normalized));
        const barHeight =
          bar.count > 0 ? Math.max(2, clampedNorm * (viewHeight - 2)) : 1;
        const x = index * barSlot + gap * 0.5;
        const y = viewHeight - barHeight;
        const fill =
          bar.count > 0
            ? profile.histogram.length > 0
              ? "#38bdf8"
              : "#f0c84a"
            : "#1e293b";

        return (
          <g
            key={`${index}-${bar.label}`}
            onMouseEnter={() =>
              onHoverBin({
                label: bar.label,
                count: bar.count,
                rangeMin: bar.rangeMin,
                rangeMax: bar.rangeMax,
              })
            }
          >
            <rect
              x={x}
              y={0}
              width={barWidth}
              height={viewHeight}
              fill="transparent"
            />
            <rect x={x} y={y} width={barWidth} height={barHeight} fill={fill}>
              <title>{`${bar.label}: ${formatInteger(bar.count)}`}</title>
            </rect>
          </g>
        );
      })}
    </svg>
  );
}
