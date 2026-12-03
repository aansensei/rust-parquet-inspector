interface DropOverlayProps {
  visible: boolean;
}

export function DropOverlay({ visible }: DropOverlayProps) {
  if (!visible) {
    return null;
  }

  return (
    <div
      className="drop-overlay"
      role="status"
      aria-live="polite"
      aria-label="Drop dataset file to open"
    >
      <div className="drop-overlay-frame">
        <div className="drop-overlay-title">DROP DATASET FILE TO INSPECT</div>
        <div className="drop-overlay-sub">
          Supported: .parquet, .csv, .tsv, .json, .ndjson, .jsonl, .sqlite, .db
        </div>
      </div>
    </div>
  );
}
