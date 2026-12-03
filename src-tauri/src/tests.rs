use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use datafusion::arrow::array::{
    BinaryArray, BooleanArray, Decimal128Array, Float64Array, Int64Array, StringArray,
    TimestampMillisecondArray,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use rusqlite::Connection;

use crate::contracts::{
    CanonicalType, CellValue, ColumnFilter, ColumnProfilesRequest, ExportFilteredRequest,
    ExportFormat, FilterOp, QueryPageRequest, RowDetailRequest, SortDirection, SortSpec,
};
use crate::engine::{
    export_filtered, get_row_count, get_row_detail, load_file, query_page, switch_sqlite_table,
};
use crate::profiler::compute_profiles;
use crate::state::AppState;

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "chroniclegrid_test_{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self { path: dir }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_sample_parquet(path: &Path) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("score", DataType::Float64, true),
        Field::new("flag", DataType::Boolean, true),
        Field::new("label", DataType::Utf8, true),
        Field::new(
            "ts",
            DataType::Timestamp(TimeUnit::Millisecond, Some("UTC".into())),
            true,
        ),
        Field::new("payload", DataType::Binary, true),
        Field::new("amount", DataType::Decimal128(10, 2), true),
    ]));

    let long_str = "x".repeat(300);
    let long_bin = vec![0xABu8; 80];

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(vec![
                9_007_199_254_740_993_i64,
                2,
                3,
                4,
                5,
            ])),
            Arc::new(Float64Array::from(vec![
                Some(12.5),
                Some(f64::NAN),
                Some(f64::INFINITY),
                Some(f64::NEG_INFINITY),
                None,
            ])),
            Arc::new(BooleanArray::from(vec![
                Some(true),
                Some(false),
                Some(true),
                None,
                Some(false),
            ])),
            Arc::new(StringArray::from(vec![
                Some(long_str.as_str()),
                Some(""),
                Some("alpha"),
                None,
                Some("alpha"),
            ])),
            Arc::new(
                TimestampMillisecondArray::from(vec![
                    Some(1_700_000_000_000),
                    Some(1_700_000_060_000),
                    None,
                    Some(1_700_000_120_000),
                    Some(1_700_000_180_000),
                ])
                .with_timezone("UTC"),
            ),
            Arc::new(BinaryArray::from(vec![
                Some(long_bin.as_slice()),
                Some(&[1u8, 2, 3][..]),
                None,
                Some(&[0xff][..]),
                Some(&[][..]),
            ])),
            Arc::new(
                Decimal128Array::from(vec![Some(12345), Some(-50), None, Some(100), Some(250)])
                    .with_precision_and_scale(10, 2)
                    .unwrap(),
            ),
        ],
    )
    .unwrap();

    let file = fs::File::create(path).unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
}

#[test]
fn test_contract_serialization_camel_case() {
    let val = CellValue::String {
        value: "abc".to_string(),
        is_truncated: true,
        full_byte_length: Some(300),
    };
    let json = serde_json::to_string(&val).unwrap();
    assert!(json.contains("\"kind\":\"string\""));
    assert!(json.contains("\"isTruncated\":true"));
    assert!(json.contains("\"fullByteLength\":300"));

    let bin = CellValue::Binary {
        preview: "0x0102".to_string(),
        byte_length: 80,
        is_truncated: true,
    };
    let bin_json = serde_json::to_string(&bin).unwrap();
    assert!(bin_json.contains("\"byteLength\":80"));
    assert!(bin_json.contains("\"isTruncated\":true"));

    let ct = serde_json::to_string(&CanonicalType::INT64).unwrap();
    assert_eq!(ct, "\"INT64\"");
}

#[tokio::test]
async fn test_parquet_load_cells_and_detail() {
    let dir = TestDir::new("parquet");
    let pq_path = dir.file("my data 日本語.parquet");
    write_sample_parquet(&pq_path);

    let state = AppState::new();
    let meta = load_file(&state, pq_path.to_string_lossy().into_owned())
        .await
        .unwrap();

    assert_eq!(meta.generation, 1);
    assert_eq!(meta.total_rows, Some(5));
    assert!(meta.is_row_count_exact);
    assert_eq!(meta.columns.len(), 7);
    assert_eq!(meta.columns[0].canonical_type, CanonicalType::INT64);
    assert_eq!(meta.columns[1].canonical_type, CanonicalType::FLOAT64);
    assert_eq!(meta.columns[4].canonical_type, CanonicalType::TIMESTAMP);

    let page = query_page(
        &state,
        QueryPageRequest {
            generation: 1,
            offset: 0,
            limit: 10,
            sorts: vec![],
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();

    assert_eq!(page.rows.len(), 5);
    assert_eq!(page.filtered_rows, Some(5));
    assert!(page.is_filtered_count_exact);

    // Row 0: Int64 > 2^53, truncated string, truncated binary, decimal, timestamp.
    match &page.rows[0].cells[0] {
        CellValue::Int64 { value } => assert_eq!(value, "9007199254740993"),
        other => panic!("expected Int64, got {other:?}"),
    }
    match &page.rows[0].cells[3] {
        CellValue::String {
            value,
            is_truncated,
            full_byte_length,
        } => {
            assert_eq!(value.chars().count(), 256);
            assert!(*is_truncated);
            assert_eq!(*full_byte_length, Some(300));
        }
        other => panic!("expected truncated String, got {other:?}"),
    }
    match &page.rows[0].cells[4] {
        CellValue::Timestamp { unit, timezone, .. } => {
            assert_eq!(unit, "ms");
            assert_eq!(timezone.as_deref(), Some("UTC"));
        }
        other => panic!("expected Timestamp, got {other:?}"),
    }
    match &page.rows[0].cells[5] {
        CellValue::Binary {
            byte_length,
            is_truncated,
            ..
        } => {
            assert_eq!(*byte_length, 80);
            assert!(*is_truncated);
        }
        other => panic!("expected Binary, got {other:?}"),
    }
    match &page.rows[0].cells[6] {
        CellValue::Decimal { value } => assert_eq!(value, "123.45"),
        other => panic!("expected Decimal, got {other:?}"),
    }

    // Special float values: NaN, Inf, NegInf, Null.
    assert!(matches!(page.rows[1].cells[1], CellValue::Nan));
    assert!(matches!(page.rows[2].cells[1], CellValue::Inf));
    assert!(matches!(page.rows[3].cells[1], CellValue::NegInf));
    assert!(matches!(page.rows[4].cells[1], CellValue::Null));

    // Row detail MUST return untruncated string.
    let detail = get_row_detail(
        &state,
        RowDetailRequest {
            generation: 1,
            row_offset: 0,
            sorts: vec![],
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();
    match &detail.fields[3].value {
        CellValue::String {
            value,
            is_truncated,
            ..
        } => {
            assert_eq!(value.len(), 300);
            assert!(!*is_truncated);
        }
        other => panic!("expected full String, got {other:?}"),
    }
}

#[tokio::test]
async fn test_csv_tsv_header_only_and_invalid_utf8_preserves_state() {
    let dir = TestDir::new("csv");
    let csv_path = dir.file("special cols.csv");
    fs::write(
        &csv_path,
        "\"Select\",\"first name\",日本語\n1,Alice,東京\n2,Bob,大阪\n",
    )
    .unwrap();

    let state = AppState::new();
    let meta = load_file(&state, csv_path.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(meta.generation, 1);
    assert_eq!(meta.total_rows, None);
    assert!(!meta.is_row_count_exact);

    let cnt = get_row_count(&state, 1).await.unwrap();
    assert_eq!(cnt.total_rows, 2);

    // Query with special column names in filter and sort.
    let page = query_page(
        &state,
        QueryPageRequest {
            generation: 1,
            offset: 0,
            limit: 10,
            sorts: vec![SortSpec {
                column: "Select".to_string(),
                direction: SortDirection::Desc,
            }],
            filter_sql: Some("\"first name\" = 'Alice'".to_string()),
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();
    assert_eq!(page.rows.len(), 1);

    // Header-only CSV (0 rows).
    let header_only = dir.file("empty_rows.tsv");
    fs::write(&header_only, "col_a\tcol_b\n").unwrap();
    let meta2 = load_file(&state, header_only.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(meta2.generation, 2);
    let cnt2 = get_row_count(&state, 2).await.unwrap();
    assert_eq!(cnt2.total_rows, 0);

    // Non-UTF8 CSV must fail and preserve generation 2.
    let bad_csv = dir.file("bad.csv");
    fs::write(&bad_csv, b"a,b\n\xff\xfe,1\n").unwrap();
    let err = load_file(&state, bad_csv.to_string_lossy().into_owned())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("UTF-8"));
    assert_eq!(state.current_generation(), 2);
    assert_eq!(get_row_count(&state, 2).await.unwrap().total_rows, 0);
}

#[tokio::test]
async fn test_json_array_and_ndjson_and_temp_cleanup() {
    let dir = TestDir::new("json");
    let arr_path = dir.file("array.json");
    fs::write(
        &arr_path,
        "[\n  {\n    \"id\": 1,\n    \"note\": \"a;b\"\n  },\n  {\n    \"id\": 2,\n    \"note\": \"hello\"\n  }\n]\n",
    )
    .unwrap();

    let state = AppState::new();
    let meta1 = load_file(&state, arr_path.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(meta1.generation, 1);
    let temp_path = state
        .get_dataset(1)
        .await
        .unwrap()
        .temp_file
        .as_ref()
        .unwrap()
        .path
        .clone();
    assert!(temp_path.exists());

    // Semicolon inside SQL string literal must be accepted.
    let page = query_page(
        &state,
        QueryPageRequest {
            generation: 1,
            offset: 0,
            limit: 10,
            sorts: vec![],
            filter_sql: Some("note = 'a;b'".to_string()),
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();
    assert_eq!(page.rows.len(), 1);

    // Load NDJSON and verify previous temp file is deleted.
    let ndjson_path = dir.file("events.jsonl");
    fs::write(&ndjson_path, "{\"id\":10}\n{\"id\":20}\n").unwrap();
    let meta2 = load_file(&state, ndjson_path.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(meta2.generation, 2);
    assert!(!temp_path.exists());
    assert_eq!(get_row_count(&state, 2).await.unwrap().total_rows, 2);
}

#[tokio::test]
async fn test_sqlite_streaming_mixed_types_and_table_switch() {
    let dir = TestDir::new("sqlite");
    let db_path = dir.file("test db.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE \"user data\" (id INTEGER, mixed_col, \"Order\" TEXT)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO \"user data\" VALUES (1, 100, 'first')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO \"user data\" VALUES (2, 'text_val', 'second')",
            [],
        )
        .unwrap();
        conn.execute("CREATE TABLE items (sku TEXT, qty INTEGER)", [])
            .unwrap();
        conn.execute("INSERT INTO items VALUES ('A1', 5), ('B2', 10)", [])
            .unwrap();
    }

    let state = AppState::new();
    let meta = load_file(&state, db_path.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(meta.generation, 1);
    assert_eq!(meta.sqlite_tables, vec!["user data", "items"]);
    assert_eq!(meta.active_table.as_deref(), Some("user data"));
    // mixed_col has integer and text so must resolve to UTF8.
    assert_eq!(meta.columns[1].canonical_type, CanonicalType::UTF8);

    let cnt1 = get_row_count(&state, 1).await.unwrap();
    assert_eq!(cnt1.total_rows, 2);

    // Switch table -> generation increments to 2.
    let meta2 = switch_sqlite_table(&state, "items".to_string())
        .await
        .unwrap();
    assert_eq!(meta2.generation, 2);
    assert_eq!(meta2.active_table.as_deref(), Some("items"));

    // Stale generation 1 must fail.
    let stale_err = get_row_count(&state, 1).await.unwrap_err();
    assert!(stale_err.to_string().contains("stale generation 1"));

    let cnt2 = get_row_count(&state, 2).await.unwrap();
    assert_eq!(cnt2.total_rows, 2);

    // Empty SQLite (0 tables) fails cleanly.
    let empty_db = dir.file("empty.sqlite");
    {
        let conn = Connection::open(&empty_db).unwrap();
        conn.execute_batch("CREATE TABLE _tmp(x INT); DROP TABLE _tmp;")
            .unwrap();
    }
    let err = load_file(&state, empty_db.to_string_lossy().into_owned())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no user tables"));

    // Zero-byte file fails cleanly too.
    let zero_db = dir.file("zero.sqlite");
    fs::write(&zero_db, b"").unwrap();
    let z_err = load_file(&state, zero_db.to_string_lossy().into_owned())
        .await
        .unwrap_err();
    assert!(z_err.to_string().contains("empty"));
}

#[tokio::test]
async fn test_sort_tie_breaking_and_sql_guard_rejection() {
    let dir = TestDir::new("sort_guard");
    let csv_path = dir.file("ties.csv");
    let mut csv_body = String::from("grp,seq\n");
    for i in 0..20 {
        csv_body.push_str(&format!("same,{i}\n"));
    }
    fs::write(&csv_path, csv_body).unwrap();

    let state = AppState::new();
    load_file(&state, csv_path.to_string_lossy().into_owned())
        .await
        .unwrap();

    let p1 = query_page(
        &state,
        QueryPageRequest {
            generation: 1,
            offset: 0,
            limit: 10,
            sorts: vec![SortSpec {
                column: "grp".to_string(),
                direction: SortDirection::Asc,
            }],
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();

    let p2 = query_page(
        &state,
        QueryPageRequest {
            generation: 1,
            offset: 10,
            limit: 10,
            sorts: vec![SortSpec {
                column: "grp".to_string(),
                direction: SortDirection::Asc,
            }],
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();

    let mut seen = std::collections::HashSet::new();
    for row in p1.rows.into_iter().chain(p2.rows.into_iter()) {
        if let CellValue::Int64 { value } = &row.cells[1] {
            seen.insert(value.clone());
        }
    }
    assert_eq!(seen.len(), 20);

    // Dangerous SQL expressions must be rejected.
    for bad_sql in [
        "1 = 1; DROP TABLE data",
        "seq IN (SELECT 1)",
        "EXISTS (SELECT 1)",
        "1 = 1 UNION SELECT 1",
        "DROP TABLE data",
        "seq = 1 LIMIT 5",
    ] {
        let res = query_page(
            &state,
            QueryPageRequest {
                generation: 1,
                offset: 0,
                limit: 5,
                sorts: vec![],
                filter_sql: Some(bad_sql.to_string()),
                search: None,
                column_filters: vec![],
            },
        )
        .await;
        assert!(res.is_err(), "expected rejection for '{bad_sql}'");
    }
}

#[tokio::test]
async fn test_profiling_and_atomic_export_roundtrip() {
    let dir = TestDir::new("prof_export");
    let pq_path = dir.file("source.parquet");
    write_sample_parquet(&pq_path);

    let state = AppState::new();
    load_file(&state, pq_path.to_string_lossy().into_owned())
        .await
        .unwrap();

    let prof_res = compute_profiles(
        &state,
        ColumnProfilesRequest {
            generation: 1,
            columns: None,
            bins: Some(12),
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap();

    assert_eq!(prof_res.profiles.len(), 7);
    let score_prof = &prof_res.profiles[1];
    assert_eq!(score_prof.total_count, 5);
    assert_eq!(score_prof.null_count, 1);
    assert_eq!(score_prof.nan_count, Some(1));
    assert_eq!(score_prof.inf_count, Some(2));
    assert_eq!(score_prof.mean, Some(12.5));
    assert!(score_prof.is_distinct_approx);

    let label_prof = &prof_res.profiles[3];
    assert!(!label_prof.top_values.is_empty());
    assert_eq!(label_prof.top_values[0].label, "alpha");
    assert_eq!(label_prof.top_values[0].count, 2);

    // Reject overwriting active source file.
    let overwrite_err = export_filtered(
        &state,
        ExportFilteredRequest {
            generation: 1,
            output_path: pq_path.to_string_lossy().into_owned(),
            format: ExportFormat::Parquet,
            sorts: vec![],
            filter_sql: None,
            search: None,
            column_filters: vec![],
        },
    )
    .await
    .unwrap_err();
    assert!(overwrite_err.to_string().contains("overwrite"));

    // Export filtered rows to CSV, Parquet, NDJSON, JSON and verify round-trip.
    let filter = vec![ColumnFilter {
        column: "flag".to_string(),
        op: FilterOp::Eq,
        value: Some("true".to_string()),
    }];

    for (name, fmt) in [
        ("out.csv", ExportFormat::Csv),
        ("out.parquet", ExportFormat::Parquet),
        ("out.ndjson", ExportFormat::Ndjson),
        ("out.json", ExportFormat::Json),
    ] {
        let out_file = dir.file(name);
        let exp = export_filtered(
            &state,
            ExportFilteredRequest {
                generation: 1,
                output_path: out_file.to_string_lossy().into_owned(),
                format: fmt,
                sorts: vec![],
                filter_sql: None,
                search: None,
                column_filters: filter.clone(),
            },
        )
        .await
        .unwrap();
        assert_eq!(exp.rows_exported, 2);
        assert!(exp.bytes_written > 0);
        assert!(out_file.exists());
    }

    // Round-trip verify exported JSON array and Parquet in a fresh state.
    let state2 = AppState::new();
    let rt_json = load_file(&state2, dir.file("out.json").to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(
        get_row_count(&state2, rt_json.generation)
            .await
            .unwrap()
            .total_rows,
        2
    );

    let rt_pq = load_file(
        &state2,
        dir.file("out.parquet").to_string_lossy().into_owned(),
    )
    .await
    .unwrap();
    assert_eq!(rt_pq.total_rows, Some(2));
}
