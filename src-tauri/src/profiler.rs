use std::ops::Not;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{anyhow, Context, Result};
use datafusion::arrow::array::{Array, Float64Array, Int64Array, UInt64Array};
use datafusion::arrow::datatypes::{DataType, TimeUnit};
use datafusion::arrow::util::display::array_value_to_string;
use datafusion::common::ScalarValue;
use datafusion::dataframe::DataFrame;
use datafusion::functions_aggregate::expr_fn::{
    approx_distinct, avg, count, max, min, stddev, sum,
};
use datafusion::logical_expr::{when, Expr};
use datafusion::prelude::{cast, col, isnan, lit};
use tokio::task::JoinSet;

use crate::cells::array_cell_to_value;
use crate::contracts::{
    CanonicalType, CellValue, ColumnProfile, ColumnProfilesRequest, ColumnProfilesResult,
    ColumnSchema, HistogramBin, TopValueEntry,
};
use crate::sql_guard::{apply_filters, column_expr, compute_filter_key};
use crate::state::{ActiveDataset, AppState, ProfileCacheKey};

const DEFAULT_BINS: u32 = 12;
const TOP_VALUES_LIMIT: usize = 8;

pub async fn compute_profiles(
    state: &AppState,
    req: ColumnProfilesRequest,
) -> Result<ColumnProfilesResult> {
    let start = Instant::now();
    let ds = state.get_dataset(req.generation).await?;
    let bins = req.bins.unwrap_or(DEFAULT_BINS).clamp(1, 64);

    let target_columns: Vec<ColumnSchema> = match &req.columns {
        Some(requested) => {
            let mut out = Vec::with_capacity(requested.len());
            for name in requested {
                let found = ds
                    .metadata
                    .columns
                    .iter()
                    .find(|c| c.name == *name)
                    .ok_or_else(|| anyhow!("unknown column '{name}'"))?;
                out.push(found.clone());
            }
            out
        }
        None => ds.metadata.columns.clone(),
    };

    let filter_key = compute_filter_key(
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    );

    // Validate filter eagerly once before spawning per-column tasks.
    let base_df = ds
        .ctx
        .table(&ds.table_name)
        .await
        .context("failed to open active table for profiling")?;
    let filtered_df = apply_filters(
        base_df,
        &ds.metadata.columns,
        req.filter_sql.as_deref(),
        req.search.as_deref(),
        &req.column_filters,
    )?;

    let mut cached_map = std::collections::HashMap::with_capacity(target_columns.len());
    let mut missing = Vec::new();

    {
        let cache = ds.profile_cache.lock().await;
        for col_schema in &target_columns {
            let key = ProfileCacheKey {
                filter_key: filter_key.clone(),
                column: col_schema.name.clone(),
                bins,
            };
            if let Some(profile) = cache.get(&key) {
                cached_map.insert(col_schema.name.clone(), profile.clone());
            } else {
                missing.push(col_schema.clone());
            }
        }
    }

    if !missing.is_empty() {
        let mut join_set = JoinSet::new();
        for col_schema in missing {
            let sem = state.profile_semaphore.clone();
            let ds_ref = ds.clone();
            let df_clone = filtered_df.clone();
            let expected_gen = req.generation;
            let current_gen_ref = state.current_generation();
            if current_gen_ref != expected_gen {
                anyhow::bail!(
                    "stale generation {expected_gen} (active generation is {current_gen_ref})"
                );
            }

            join_set.spawn(async move {
                let _permit = sem
                    .acquire_owned()
                    .await
                    .map_err(|e| anyhow!("profile semaphore closed: {e}"))?;
                let profile = profile_single_column(&ds_ref, df_clone, &col_schema, bins).await?;
                Ok::<(String, ColumnProfile), anyhow::Error>((col_schema.name, profile))
            });
        }

        let mut newly_computed = Vec::new();
        while let Some(res) = join_set.join_next().await {
            // Abort early if dataset generation changed while profiling was running.
            let active_now = state.current_generation();
            if active_now != req.generation {
                join_set.abort_all();
                anyhow::bail!(
                    "stale generation {} (active generation is {active_now})",
                    req.generation
                );
            }
            let (name, profile) = res.map_err(|e| anyhow!("profile task panicked: {e}"))??;
            newly_computed.push((name, profile));
        }

        let mut cache = ds.profile_cache.lock().await;
        for (name, profile) in newly_computed {
            let key = ProfileCacheKey {
                filter_key: filter_key.clone(),
                column: name.clone(),
                bins,
            };
            cache.insert(key, profile.clone());
            cached_map.insert(name, profile);
        }
    }

    let mut profiles = Vec::with_capacity(target_columns.len());
    for col_schema in &target_columns {
        let p = cached_map
            .remove(&col_schema.name)
            .ok_or_else(|| anyhow!("missing profile result for '{}'", col_schema.name))?;
        profiles.push(p);
    }

    Ok(ColumnProfilesResult {
        generation: req.generation,
        compute_time_ms: start.elapsed().as_secs_f64() * 1000.0,
        profiles,
    })
}

async fn profile_single_column(
    ds: &ActiveDataset,
    df: DataFrame,
    col_schema: &ColumnSchema,
    bins: u32,
) -> Result<ColumnProfile> {
    let field = ds
        .arrow_schema
        .field_with_name(&col_schema.name)
        .with_context(|| format!("missing Arrow field '{}'", col_schema.name))?;
    let dt = field.data_type().clone();
    let c_expr = column_expr(&col_schema.name);

    let null_indicator = when(c_expr.clone().is_null(), lit(1_i64))
        .otherwise(lit(0_i64))
        .context("failed to build null indicator expression")?;

    let mut aggs = vec![
        count(lit(1_i64)).alias("total_count"),
        sum(null_indicator).alias("null_count"),
    ];

    let supports_distinct = !matches!(
        dt,
        DataType::List(_)
            | DataType::LargeList(_)
            | DataType::FixedSizeList(_, _)
            | DataType::Struct(_)
            | DataType::Map(_, _)
            | DataType::Union(_, _)
            | DataType::Null
    );
    if supports_distinct {
        // DataFusion approx_distinct rejects Float16/Float32/Float64 directly; cast floats to Utf8.
        let distinct_input = match col_schema.canonical_type {
            CanonicalType::FLOAT64 => cast(c_expr.clone(), DataType::Utf8),
            _ => c_expr.clone(),
        };
        aggs.push(approx_distinct(distinct_input).alias("distinct_count"));
    }

    match col_schema.canonical_type {
        CanonicalType::FLOAT64 => {
            let f_expr = cast(c_expr.clone(), DataType::Float64);
            let is_nan = f_expr.clone().is_not_null().and(isnan(f_expr.clone()));
            let is_inf = f_expr.clone().is_not_null().and(
                f_expr
                    .clone()
                    .eq(lit(f64::INFINITY))
                    .or(f_expr.clone().eq(lit(f64::NEG_INFINITY))),
            );
            let is_finite = f_expr
                .clone()
                .is_not_null()
                .and(isnan(f_expr.clone()).not())
                .and(f_expr.clone().not_eq(lit(f64::INFINITY)))
                .and(f_expr.clone().not_eq(lit(f64::NEG_INFINITY)));

            let finite_val = when(is_finite, f_expr)
                .otherwise(lit(ScalarValue::Float64(None)))
                .context("failed to build finite float expression")?;

            let nan_flag = when(is_nan, lit(1_i64))
                .otherwise(lit(0_i64))
                .context("failed to build nan indicator")?;
            let inf_flag = when(is_inf, lit(1_i64))
                .otherwise(lit(0_i64))
                .context("failed to build inf indicator")?;

            aggs.push(sum(nan_flag).alias("nan_count"));
            aggs.push(sum(inf_flag).alias("inf_count"));
            aggs.push(min(finite_val.clone()).alias("min_val"));
            aggs.push(max(finite_val.clone()).alias("max_val"));
            aggs.push(avg(finite_val.clone()).alias("mean_val"));
            aggs.push(stddev(finite_val).alias("std_val"));
        }
        CanonicalType::INT64 => {
            let f_expr = cast(c_expr.clone(), DataType::Float64);
            aggs.push(min(c_expr.clone()).alias("min_val"));
            aggs.push(max(c_expr.clone()).alias("max_val"));
            aggs.push(avg(f_expr.clone()).alias("mean_val"));
            aggs.push(stddev(f_expr).alias("std_val"));
        }
        CanonicalType::TIMESTAMP => {
            let epoch_expr = cast(cast(c_expr.clone(), DataType::Int64), DataType::Float64);
            aggs.push(min(c_expr.clone()).alias("min_val"));
            aggs.push(max(c_expr.clone()).alias("max_val"));
            aggs.push(avg(epoch_expr.clone()).alias("mean_val"));
            aggs.push(stddev(epoch_expr).alias("std_val"));
        }
        CanonicalType::UTF8 | CanonicalType::BOOL => {
            aggs.push(min(c_expr.clone()).alias("min_val"));
            aggs.push(max(c_expr.clone()).alias("max_val"));
        }
        CanonicalType::OTHER => {
            if matches!(
                dt,
                DataType::Date32
                    | DataType::Date64
                    | DataType::Decimal128(_, _)
                    | DataType::Decimal256(_, _)
            ) {
                aggs.push(min(c_expr.clone()).alias("min_val"));
                aggs.push(max(c_expr.clone()).alias("max_val"));
            }
        }
    }

    let agg_df = df
        .clone()
        .aggregate(Vec::<Expr>::new(), aggs)
        .with_context(|| {
            format!(
                "failed to build profile aggregate for '{}'",
                col_schema.name
            )
        })?;
    let batches = agg_df.collect().await.with_context(|| {
        format!(
            "failed to compute profile aggregate for '{}'",
            col_schema.name
        )
    })?;

    let Some(batch) = batches.first() else {
        return Ok(empty_profile(col_schema));
    };
    if batch.num_rows() == 0 {
        return Ok(empty_profile(col_schema));
    }

    let total_count = read_u64_col(batch, "total_count").unwrap_or(0);
    let null_count = read_u64_col(batch, "null_count").unwrap_or(0);
    let distinct_count = read_u64_col(batch, "distinct_count");
    let nan_count = read_u64_col(batch, "nan_count");
    let inf_count = read_u64_col(batch, "inf_count");
    let mean = read_finite_f64_col(batch, "mean_val");
    let std_dev = read_finite_f64_col(batch, "std_val");

    let min_cell = read_cell_col(batch, "min_val")?;
    let max_cell = read_cell_col(batch, "max_val")?;

    let mut histogram = Vec::new();
    let mut top_values = Vec::new();

    match col_schema.canonical_type {
        CanonicalType::INT64 | CanonicalType::FLOAT64 => {
            if let (Some(min_num), Some(max_num)) = (
                read_numeric_as_f64(batch, "min_val"),
                read_numeric_as_f64(batch, "max_val"),
            ) {
                let numeric_expr = cast(c_expr.clone(), DataType::Float64);
                let finite_filter = if col_schema.canonical_type == CanonicalType::FLOAT64 {
                    numeric_expr
                        .clone()
                        .is_not_null()
                        .and(isnan(numeric_expr.clone()).not())
                        .and(numeric_expr.clone().not_eq(lit(f64::INFINITY)))
                        .and(numeric_expr.clone().not_eq(lit(f64::NEG_INFINITY)))
                } else {
                    numeric_expr.clone().is_not_null()
                };
                histogram = compute_numeric_histogram(
                    df.clone(),
                    numeric_expr,
                    finite_filter,
                    min_num,
                    max_num,
                    bins,
                    None,
                )
                .await?;
            }
        }
        CanonicalType::TIMESTAMP => {
            if let (Some(min_num), Some(max_num)) = (
                read_numeric_as_f64(batch, "min_val"),
                read_numeric_as_f64(batch, "max_val"),
            ) {
                let numeric_expr = cast(cast(c_expr.clone(), DataType::Int64), DataType::Float64);
                let non_null_filter = c_expr.clone().is_not_null();
                let ts_unit = match &dt {
                    DataType::Timestamp(u, _) => Some(*u),
                    _ => None,
                };
                histogram = compute_numeric_histogram(
                    df.clone(),
                    numeric_expr,
                    non_null_filter,
                    min_num,
                    max_num,
                    bins,
                    ts_unit,
                )
                .await?;
            }
        }
        CanonicalType::UTF8 | CanonicalType::BOOL | CanonicalType::OTHER => {
            if supports_distinct && total_count > null_count {
                top_values = compute_top_values(df, c_expr, TOP_VALUES_LIMIT).await?;
                let max_count = top_values.iter().map(|t| t.count).max().unwrap_or(0);
                histogram = top_values
                    .iter()
                    .map(|entry| HistogramBin {
                        label: entry.label.clone(),
                        range_min: None,
                        range_max: None,
                        count: entry.count,
                        normalized: if max_count > 0 {
                            entry.count as f64 / max_count as f64
                        } else {
                            0.0
                        },
                    })
                    .collect();
            }
        }
    }

    Ok(ColumnProfile {
        column: col_schema.name.clone(),
        canonical_type: col_schema.canonical_type,
        total_count,
        null_count,
        distinct_count,
        is_distinct_approx: distinct_count.is_some(),
        min: min_cell,
        max: max_cell,
        mean,
        std_dev,
        nan_count,
        inf_count,
        histogram,
        top_values,
    })
}

async fn compute_numeric_histogram(
    df: DataFrame,
    numeric_expr: Expr,
    valid_filter: Expr,
    min_val: f64,
    max_val: f64,
    bins: u32,
    ts_unit: Option<TimeUnit>,
) -> Result<Vec<HistogramBin>> {
    if !min_val.is_finite() || !max_val.is_finite() {
        return Ok(Vec::new());
    }

    let filtered = df
        .filter(valid_filter)
        .context("failed to filter valid values for histogram")?;

    if (max_val - min_val).abs() <= f64::EPSILON {
        let cnt_batches = filtered
            .aggregate(Vec::<Expr>::new(), vec![count(lit(1_i64)).alias("cnt")])?
            .collect()
            .await?;
        let cnt = cnt_batches
            .first()
            .and_then(|b| read_u64_col(b, "cnt"))
            .unwrap_or(0);
        if cnt == 0 {
            return Ok(Vec::new());
        }
        return Ok(vec![HistogramBin {
            label: format_bin_value(min_val, ts_unit),
            range_min: Some(min_val),
            range_max: Some(max_val),
            count: cnt,
            normalized: 1.0,
        }]);
    }

    let step = (max_val - min_val) / f64::from(bins);
    let mut bin_aggs = Vec::with_capacity(bins as usize);
    let mut ranges = Vec::with_capacity(bins as usize);

    for i in 0..bins {
        let lo = min_val + f64::from(i) * step;
        let hi = if i + 1 == bins {
            max_val
        } else {
            min_val + f64::from(i + 1) * step
        };
        let cond = if i + 1 == bins {
            numeric_expr
                .clone()
                .gt_eq(lit(lo))
                .and(numeric_expr.clone().lt_eq(lit(hi)))
        } else {
            numeric_expr
                .clone()
                .gt_eq(lit(lo))
                .and(numeric_expr.clone().lt(lit(hi)))
        };
        let bin_expr = when(cond, lit(1_i64))
            .otherwise(lit(0_i64))
            .context("failed to build histogram bin expression")?;
        bin_aggs.push(sum(bin_expr).alias(format!("b_{i}")));
        ranges.push((lo, hi));
    }

    let hist_batches = filtered
        .aggregate(Vec::<Expr>::new(), bin_aggs)
        .context("failed to plan histogram aggregate")?
        .collect()
        .await
        .context("failed to execute histogram aggregate")?;

    let Some(batch) = hist_batches.first() else {
        return Ok(Vec::new());
    };

    let mut counts = Vec::with_capacity(bins as usize);
    let mut max_cnt = 0_u64;
    for i in 0..bins {
        let cnt = read_u64_col(batch, &format!("b_{i}")).unwrap_or(0);
        if cnt > max_cnt {
            max_cnt = cnt;
        }
        counts.push(cnt);
    }

    let out = ranges
        .into_iter()
        .zip(counts)
        .map(|((lo, hi), cnt)| HistogramBin {
            label: format!(
                "{}..{}",
                format_bin_value(lo, ts_unit),
                format_bin_value(hi, ts_unit)
            ),
            range_min: Some(lo),
            range_max: Some(hi),
            count: cnt,
            normalized: if max_cnt > 0 {
                cnt as f64 / max_cnt as f64
            } else {
                0.0
            },
        })
        .collect();

    Ok(out)
}

async fn compute_top_values(
    df: DataFrame,
    c_expr: Expr,
    limit: usize,
) -> Result<Vec<TopValueEntry>> {
    let grouped = df
        .filter(c_expr.clone().is_not_null())
        .context("failed to filter nulls for top values")?
        .aggregate(vec![c_expr.clone()], vec![count(lit(1_i64)).alias("cnt")])
        .context("failed to aggregate top values")?
        .sort(vec![
            col("cnt").sort(false, false),
            c_expr.sort(true, false),
        ])
        .context("failed to sort top values")?
        .limit(0, Some(limit))
        .context("failed to limit top values")?;

    let batches = grouped
        .collect()
        .await
        .context("failed to collect top values")?;

    let mut entries = Vec::new();
    for batch in &batches {
        let val_arr = batch.column(0);
        let cnt_arr = batch
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .ok_or_else(|| anyhow!("expected Int64Array for top value count"))?;

        for row in 0..batch.num_rows() {
            let cell = array_cell_to_value(val_arr.as_ref(), row, true)?;
            let label =
                array_value_to_string(val_arr.as_ref(), row).unwrap_or_else(|_| String::new());
            let count = cnt_arr.value(row).max(0) as u64;
            entries.push(TopValueEntry {
                value: cell,
                label,
                count,
            });
        }
    }

    Ok(entries)
}

fn empty_profile(col_schema: &ColumnSchema) -> ColumnProfile {
    ColumnProfile {
        column: col_schema.name.clone(),
        canonical_type: col_schema.canonical_type,
        total_count: 0,
        null_count: 0,
        distinct_count: Some(0),
        is_distinct_approx: true,
        min: None,
        max: None,
        mean: None,
        std_dev: None,
        nan_count: None,
        inf_count: None,
        histogram: Vec::new(),
        top_values: Vec::new(),
    }
}

fn read_u64_col(batch: &datafusion::arrow::record_batch::RecordBatch, name: &str) -> Option<u64> {
    let idx = batch.schema().index_of(name).ok()?;
    let arr = batch.column(idx);
    if arr.is_null(0) {
        return None;
    }
    if let Some(a) = arr.as_any().downcast_ref::<Int64Array>() {
        return Some(a.value(0).max(0) as u64);
    }
    if let Some(a) = arr.as_any().downcast_ref::<UInt64Array>() {
        return Some(a.value(0));
    }
    None
}

fn read_finite_f64_col(
    batch: &datafusion::arrow::record_batch::RecordBatch,
    name: &str,
) -> Option<f64> {
    let idx = batch.schema().index_of(name).ok()?;
    let arr = batch.column(idx);
    if arr.is_null(0) {
        return None;
    }
    let a = arr.as_any().downcast_ref::<Float64Array>()?;
    let v = a.value(0);
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

fn read_numeric_as_f64(
    batch: &datafusion::arrow::record_batch::RecordBatch,
    name: &str,
) -> Option<f64> {
    let idx = batch.schema().index_of(name).ok()?;
    let arr = batch.column(idx);
    if arr.is_null(0) {
        return None;
    }
    match array_cell_to_value(arr.as_ref(), 0, false).ok()? {
        CellValue::Float64 { value } if value.is_finite() => Some(value),
        CellValue::Int64 { value } => value.parse::<f64>().ok().filter(|v| v.is_finite()),
        CellValue::Timestamp { .. } => {
            // Convert Timestamp scalar to epoch value via Arrow Int64 physical representation.
            let casted = datafusion::arrow::compute::cast(arr, &DataType::Int64).ok()?;
            let i_arr = casted.as_any().downcast_ref::<Int64Array>()?;
            Some(i_arr.value(0) as f64)
        }
        _ => None,
    }
}

fn read_cell_col(
    batch: &datafusion::arrow::record_batch::RecordBatch,
    name: &str,
) -> Result<Option<CellValue>> {
    let Ok(idx) = batch.schema().index_of(name) else {
        return Ok(None);
    };
    let arr = batch.column(idx);
    if arr.is_null(0) {
        return Ok(None);
    }
    Ok(Some(array_cell_to_value(arr.as_ref(), 0, true)?))
}

fn format_bin_value(val: f64, ts_unit: Option<TimeUnit>) -> String {
    if let Some(unit) = ts_unit {
        let arr: Arc<dyn Array> = match unit {
            TimeUnit::Second => {
                Arc::new(datafusion::arrow::array::TimestampSecondArray::from(vec![
                    Some(val as i64),
                ]))
            }
            TimeUnit::Millisecond => Arc::new(
                datafusion::arrow::array::TimestampMillisecondArray::from(vec![Some(val as i64)]),
            ),
            TimeUnit::Microsecond => Arc::new(
                datafusion::arrow::array::TimestampMicrosecondArray::from(vec![Some(val as i64)]),
            ),
            TimeUnit::Nanosecond => Arc::new(
                datafusion::arrow::array::TimestampNanosecondArray::from(vec![Some(val as i64)]),
            ),
        };
        if let Ok(s) = array_value_to_string(arr.as_ref(), 0) {
            return s;
        }
    }
    if val.abs() >= 10000.0 || (val.abs() > 0.0 && val.abs() < 0.01) {
        format!("{val:.2e}")
    } else if (val.fract()).abs() < 1e-9 {
        format!("{val:.0}")
    } else {
        format!("{val:.2}")
    }
}
