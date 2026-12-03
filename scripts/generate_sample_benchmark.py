"""Deterministic 200,000-row Parquet benchmark generator for ChronicleGrid.

Generates sample_benchmark.parquet at the workspace root with fixed seed and
edge-case coverage across Int64 (> 2^53), Float64 (NaN, Inf, -Inf, NULL),
Utf8 (long text, Unicode, empty string, NULL), Timestamp (UTC), and Bool.
"""

from __future__ import annotations

import pathlib
import sys
import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq

SEED = 20261130
ROW_COUNT = 200_000
MAX_SAFE_INT_PLUS_ONE = (1 << 53) + 1  # 9007199254740993


def build_table() -> pa.Table:
    rng = np.random.default_rng(SEED)
    indices = np.arange(ROW_COUNT, dtype=np.int64)

    # Int64 column with values strictly beyond JS Number.MAX_SAFE_INTEGER (2^53 - 1).
    big_ints = np.where(
        indices % 2 == 0,
        MAX_SAFE_INT_PLUS_ONE + indices * 131,
        -(MAX_SAFE_INT_PLUS_ONE + indices * 97),
    )
    big_int_mask = rng.random(ROW_COUNT) < 0.02
    big_int_arr = pa.array(big_ints, type=pa.int64(), mask=big_int_mask)

    # Float64 column with finite values, NaN, +Inf, -Inf, and NULL.
    floats = rng.normal(loc=1250.0, scale=420.5, size=ROW_COUNT).astype(np.float64)
    special_roll = rng.random(ROW_COUNT)
    floats[special_roll < 0.02] = np.nan
    floats[(special_roll >= 0.02) & (special_roll < 0.03)] = np.inf
    floats[(special_roll >= 0.03) & (special_roll < 0.04)] = -np.inf
    float_mask = (special_roll >= 0.04) & (special_roll < 0.07)
    float_arr = pa.array(floats, type=pa.float64(), mask=float_mask)

    # Utf8 column with standard labels, Unicode, empty strings, long strings (>512 chars), and NULL.
    unicode_samples = [
        "telemetry-ok",
        "café ☕ espresso",
        "東京データ解析",
        "naïve-résumé-über",
        "🚀_rocket_stage",
        "Ελληνικά_δεδομένα",
    ]
    long_block = (
        "ChronicleGrid_long_payload_segment_[UTF8_CHECK_αβγδ_日本語]_0123456789_" * 14
    )
    text_roll = rng.random(ROW_COUNT)
    sample_idx = rng.integers(0, len(unicode_samples), size=ROW_COUNT)
    event_names: list[str | None] = []
    for i in range(ROW_COUNT):
        r = text_roll[i]
        if r < 0.03:
            event_names.append(None)
        elif r < 0.05:
            event_names.append("")
        elif r < 0.08:
            event_names.append(f"row_{i}_{long_block}")
        else:
            event_names.append(f"{unicode_samples[sample_idx[i]]}_{i % 500}")
    event_arr = pa.array(event_names, type=pa.string())

    # Low-cardinality Utf8 category column for Top Values and categorical profiling.
    categories_pool = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"]
    cat_idx = rng.integers(0, len(categories_pool), size=ROW_COUNT)
    cat_null = rng.random(ROW_COUNT) < 0.025
    cat_values = [
        None if cat_null[i] else categories_pool[cat_idx[i]] for i in range(ROW_COUNT)
    ]
    cat_arr = pa.array(cat_values, type=pa.string())

    # Timestamp (microseconds, UTC) starting 2025-01-01T00:00:00Z + deterministic jitter.
    base_us = 1_735_689_600_000_000
    ts_offsets = indices * 15_000_000 + rng.integers(0, 5_000_000, size=ROW_COUNT)
    ts_mask = rng.random(ROW_COUNT) < 0.02
    ts_arr = pa.array(
        base_us + ts_offsets,
        type=pa.timestamp("us", tz="UTC"),
        mask=ts_mask,
    )

    # Boolean column with NULLs.
    bool_vals = rng.random(ROW_COUNT) < 0.62
    bool_mask = rng.random(ROW_COUNT) < 0.02
    bool_arr = pa.array(bool_vals, type=pa.bool_(), mask=bool_mask)

    return pa.table(
        {
            "id": pa.array(indices, type=pa.int64()),
            "big_int_id": big_int_arr,
            "metric_value": float_arr,
            "event_name": event_arr,
            "category": cat_arr,
            "created_at": ts_arr,
            "is_active": bool_arr,
        }
    )


def main() -> int:
    repo_root = pathlib.Path(__file__).resolve().parent.parent
    out_path = repo_root / "sample_benchmark.parquet"
    table = build_table()
    pq.write_table(table, out_path, compression="zstd")
    size_mb = out_path.stat().st_size / (1024 * 1024)
    print(
        f"Generated {out_path} ({table.num_rows} rows, {table.num_columns} columns, {size_mb:.2f} MiB)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
