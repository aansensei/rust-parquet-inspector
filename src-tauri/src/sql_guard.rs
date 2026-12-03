use anyhow::{anyhow, Context, Result};
use datafusion::arrow::datatypes::DataType;
use datafusion::common::{Column, ScalarValue};
use datafusion::dataframe::DataFrame;
use datafusion::logical_expr::{Expr, Like, Operator, SortExpr};
use datafusion::prelude::{cast, lit};
use datafusion::sql::parser::DFParser;
use datafusion::sql::sqlparser::ast::{Expr as SqlExpr, SetExpr, Statement};

use crate::contracts::{
    CanonicalType, ColumnFilter, ColumnSchema, FilterOp, SortDirection, SortSpec,
};

pub fn column_expr(name: &str) -> Expr {
    Expr::Column(Column::new_unqualified(name))
}

/// Validates that `filter_sql` parses as a single boolean WHERE predicate with no
/// multi-statements, DDL/DML, set operations, or subqueries, then binds it via DataFusion.
pub fn parse_safe_filter_sql(df: &DataFrame, filter_sql: &str) -> Result<Expr> {
    let trimmed = filter_sql.trim();
    if trimmed.is_empty() {
        anyhow::bail!("filter expression is empty");
    }

    let synthetic_sql = format!("SELECT 1 WHERE {trimmed}");
    let statements = DFParser::parse_sql(&synthetic_sql)
        .map_err(|e| anyhow!("invalid filter expression: {e}"))?;

    if statements.len() != 1 {
        anyhow::bail!("invalid filter expression: multiple SQL statements are not allowed");
    }

    let stmt_str = statements
        .front()
        .ok_or_else(|| anyhow!("invalid filter expression: empty statement"))?;

    let df_stmt = stmt_str;
    match df_stmt {
        datafusion::sql::parser::Statement::Statement(sql_stmt) => {
            validate_where_only_statement(sql_stmt)?;
        }
        _ => {
            anyhow::bail!("invalid filter expression: only boolean WHERE predicates are allowed");
        }
    }

    df.parse_sql_expr(trimmed)
        .map_err(|e| anyhow!("invalid filter expression: {e}"))
}

fn validate_where_only_statement(stmt: &Statement) -> Result<()> {
    let Statement::Query(query) = stmt else {
        anyhow::bail!("invalid filter expression: DDL/DML statements are not allowed");
    };

    if query.with.is_some()
        || query.order_by.is_some()
        || query.limit_clause.is_some()
        || query.fetch.is_some()
        || !query.locks.is_empty()
    {
        anyhow::bail!("invalid filter expression: query clauses are not allowed");
    }

    let SetExpr::Select(select) = query.body.as_ref() else {
        anyhow::bail!("invalid filter expression: set operations are not allowed");
    };

    if !select.from.is_empty()
        || select.having.is_some()
        || select.qualify.is_some()
        || select.distinct.is_some()
        || select.into.is_some()
        || select.projection.len() != 1
    {
        anyhow::bail!("invalid filter expression: FROM or extra clauses are not allowed");
    }

    let Some(where_expr) = &select.selection else {
        anyhow::bail!("invalid filter expression: missing predicate");
    };

    validate_no_subqueries(where_expr)
}

fn validate_no_subqueries(expr: &SqlExpr) -> Result<()> {
    match expr {
        SqlExpr::Subquery(_)
        | SqlExpr::InSubquery { .. }
        | SqlExpr::Exists { .. }
        | SqlExpr::AnyOp { .. }
        | SqlExpr::AllOp { .. } => {
            anyhow::bail!("invalid filter expression: subqueries are not allowed");
        }
        SqlExpr::BinaryOp { left, right, .. } => {
            validate_no_subqueries(left)?;
            validate_no_subqueries(right)?;
        }
        SqlExpr::UnaryOp { expr, .. } => validate_no_subqueries(expr)?,
        SqlExpr::Nested(inner) => validate_no_subqueries(inner)?,
        SqlExpr::IsNull(inner)
        | SqlExpr::IsNotNull(inner)
        | SqlExpr::IsTrue(inner)
        | SqlExpr::IsNotTrue(inner)
        | SqlExpr::IsFalse(inner)
        | SqlExpr::IsNotFalse(inner)
        | SqlExpr::IsUnknown(inner)
        | SqlExpr::IsNotUnknown(inner) => validate_no_subqueries(inner)?,
        SqlExpr::IsDistinctFrom(a, b) | SqlExpr::IsNotDistinctFrom(a, b) => {
            validate_no_subqueries(a)?;
            validate_no_subqueries(b)?;
        }
        SqlExpr::Between {
            expr, low, high, ..
        } => {
            validate_no_subqueries(expr)?;
            validate_no_subqueries(low)?;
            validate_no_subqueries(high)?;
        }
        SqlExpr::InList { expr, list, .. } => {
            validate_no_subqueries(expr)?;
            for item in list {
                validate_no_subqueries(item)?;
            }
        }
        SqlExpr::Like { expr, pattern, .. } | SqlExpr::ILike { expr, pattern, .. } => {
            validate_no_subqueries(expr)?;
            validate_no_subqueries(pattern)?;
        }
        SqlExpr::Cast { expr, .. } => validate_no_subqueries(expr)?,
        SqlExpr::Case {
            operand,
            conditions,
            else_result,
            ..
        } => {
            if let Some(op) = operand {
                validate_no_subqueries(op)?;
            }
            for cw in conditions {
                validate_no_subqueries(&cw.condition)?;
                validate_no_subqueries(&cw.result)?;
            }
            if let Some(el) = else_result {
                validate_no_subqueries(el)?;
            }
        }
        SqlExpr::Function(func) => {
            if let datafusion::sql::sqlparser::ast::FunctionArguments::List(arg_list) = &func.args {
                for arg in &arg_list.args {
                    if let datafusion::sql::sqlparser::ast::FunctionArg::Unnamed(
                        datafusion::sql::sqlparser::ast::FunctionArgExpr::Expr(e),
                    )
                    | datafusion::sql::sqlparser::ast::FunctionArg::Named {
                        arg: datafusion::sql::sqlparser::ast::FunctionArgExpr::Expr(e),
                        ..
                    } = arg
                    {
                        validate_no_subqueries(e)?;
                    }
                }
            }
        }
        SqlExpr::Tuple(items) => {
            for item in items {
                validate_no_subqueries(item)?;
            }
        }
        SqlExpr::Extract { expr, .. }
        | SqlExpr::Ceil { expr, .. }
        | SqlExpr::Floor { expr, .. } => validate_no_subqueries(expr)?,
        SqlExpr::Substring {
            expr,
            substring_from,
            substring_for,
            ..
        } => {
            validate_no_subqueries(expr)?;
            if let Some(e) = substring_from {
                validate_no_subqueries(e)?;
            }
            if let Some(e) = substring_for {
                validate_no_subqueries(e)?;
            }
        }
        SqlExpr::Trim {
            expr,
            trim_what,
            trim_characters,
            ..
        } => {
            validate_no_subqueries(expr)?;
            if let Some(e) = trim_what {
                validate_no_subqueries(e)?;
            }
            if let Some(chars) = trim_characters {
                for e in chars {
                    validate_no_subqueries(e)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn escape_like_pattern(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn build_ilike_contains(col_expr: Expr, needle: &str) -> Expr {
    let pattern = format!("%{}%", escape_like_pattern(needle));
    Expr::Like(Like::new(
        false,
        Box::new(cast(col_expr, DataType::Utf8)),
        Box::new(lit(pattern)),
        Some('\\'),
        true,
    ))
}

fn find_column<'a>(columns: &'a [ColumnSchema], name: &str) -> Result<&'a ColumnSchema> {
    columns
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| anyhow!("unknown column '{name}'"))
}

fn build_column_filter_expr(
    df: &DataFrame,
    columns: &[ColumnSchema],
    cf: &ColumnFilter,
) -> Result<Expr> {
    let col_schema = find_column(columns, &cf.column)?;
    let col_expr = column_expr(&cf.column);

    match cf.op {
        FilterOp::IsNull => Ok(col_expr.is_null()),
        FilterOp::IsNotNull => Ok(col_expr.is_not_null()),
        FilterOp::Contains => {
            let needle = cf
                .value
                .as_deref()
                .ok_or_else(|| anyhow!("filter 'contains' on '{}' requires a value", cf.column))?;
            Ok(build_ilike_contains(col_expr, needle))
        }
        FilterOp::Eq
        | FilterOp::Neq
        | FilterOp::Gt
        | FilterOp::Gte
        | FilterOp::Lt
        | FilterOp::Lte => {
            let raw_val = cf
                .value
                .as_deref()
                .ok_or_else(|| anyhow!("filter on '{}' requires a value", cf.column))?;

            let arrow_field = df
                .schema()
                .as_arrow()
                .field_with_name(&cf.column)
                .with_context(|| format!("missing schema field '{}'", cf.column))?;

            let rhs = parse_typed_literal(raw_val, col_schema, arrow_field.data_type())?;

            let op = match cf.op {
                FilterOp::Eq => Operator::Eq,
                FilterOp::Neq => Operator::NotEq,
                FilterOp::Gt => Operator::Gt,
                FilterOp::Gte => Operator::GtEq,
                FilterOp::Lt => Operator::Lt,
                FilterOp::Lte => Operator::LtEq,
                FilterOp::Contains | FilterOp::IsNull | FilterOp::IsNotNull => {
                    return Err(anyhow!("unreachable filter operator"))
                }
            };

            Ok(Expr::BinaryExpr(datafusion::logical_expr::BinaryExpr::new(
                Box::new(col_expr),
                op,
                Box::new(rhs),
            )))
        }
    }
}

fn parse_typed_literal(raw: &str, col_schema: &ColumnSchema, dt: &DataType) -> Result<Expr> {
    match col_schema.canonical_type {
        CanonicalType::INT64 => {
            let trimmed = raw.trim();
            match dt {
                DataType::UInt8 | DataType::UInt16 | DataType::UInt32 | DataType::UInt64 => {
                    let v: u64 = trimmed.parse().with_context(|| {
                        format!(
                            "invalid unsigned integer '{raw}' for column '{}'",
                            col_schema.name
                        )
                    })?;
                    Ok(Expr::Cast(datafusion::logical_expr::Cast::new(
                        Box::new(lit(ScalarValue::UInt64(Some(v)))),
                        dt.clone(),
                    )))
                }
                _ => {
                    let v: i64 = trimmed.parse().with_context(|| {
                        format!("invalid integer '{raw}' for column '{}'", col_schema.name)
                    })?;
                    Ok(Expr::Cast(datafusion::logical_expr::Cast::new(
                        Box::new(lit(ScalarValue::Int64(Some(v)))),
                        dt.clone(),
                    )))
                }
            }
        }
        CanonicalType::FLOAT64 => {
            let trimmed = raw.trim();
            let v: f64 = trimmed.parse().with_context(|| {
                format!("invalid float '{raw}' for column '{}'", col_schema.name)
            })?;
            Ok(Expr::Cast(datafusion::logical_expr::Cast::new(
                Box::new(lit(ScalarValue::Float64(Some(v)))),
                dt.clone(),
            )))
        }
        CanonicalType::BOOL => {
            let trimmed = raw.trim().to_ascii_lowercase();
            let b = match trimmed.as_str() {
                "true" | "1" | "yes" => true,
                "false" | "0" | "no" => false,
                _ => anyhow::bail!("invalid boolean '{raw}' for column '{}'", col_schema.name),
            };
            Ok(lit(b))
        }
        CanonicalType::UTF8 => Ok(cast(lit(raw), dt.clone())),
        CanonicalType::TIMESTAMP | CanonicalType::OTHER => Ok(cast(lit(raw), dt.clone())),
    }
}

/// Applies validated `filter_sql`, `search`, and `column_filters` to a DataFrame.
pub fn apply_filters(
    mut df: DataFrame,
    columns: &[ColumnSchema],
    filter_sql: Option<&str>,
    search: Option<&str>,
    column_filters: &[ColumnFilter],
) -> Result<DataFrame> {
    if let Some(sql) = filter_sql {
        let trimmed = sql.trim();
        if !trimmed.is_empty() {
            let pred = parse_safe_filter_sql(&df, trimmed)?;
            df = df
                .filter(pred)
                .map_err(|e| anyhow!("invalid filter expression: {e}"))?;
        }
    }

    for cf in column_filters {
        let pred = build_column_filter_expr(&df, columns, cf)?;
        df = df
            .filter(pred)
            .with_context(|| format!("failed to apply filter on column '{}'", cf.column))?;
    }

    if let Some(search_str) = search {
        let needle = search_str.trim();
        if !needle.is_empty() {
            let mut combined: Option<Expr> = None;
            for col_schema in columns {
                if !is_searchable_type(col_schema) {
                    continue;
                }
                let term = build_ilike_contains(column_expr(&col_schema.name), needle);
                combined = Some(match combined {
                    Some(prev) => prev.or(term),
                    None => term,
                });
            }
            if let Some(pred) = combined {
                df = df.filter(pred).context("failed to apply search filter")?;
            }
        }
    }

    Ok(df)
}

fn is_searchable_type(col: &ColumnSchema) -> bool {
    matches!(
        col.canonical_type,
        CanonicalType::INT64
            | CanonicalType::FLOAT64
            | CanonicalType::UTF8
            | CanonicalType::TIMESTAMP
            | CanonicalType::BOOL
    )
}

fn is_sortable_arrow_type(dt: &DataType) -> bool {
    !matches!(
        dt,
        DataType::List(_)
            | DataType::LargeList(_)
            | DataType::FixedSizeList(_, _)
            | DataType::Struct(_)
            | DataType::Map(_, _)
            | DataType::Union(_, _)
            | DataType::Null
    )
}

/// Applies validated `SortSpec`s and appends deterministic tie-breakers across remaining
/// sortable columns so duplicate sort keys retain identical paging order across requests.
pub fn apply_sorts(
    mut df: DataFrame,
    columns: &[ColumnSchema],
    sorts: &[SortSpec],
) -> Result<DataFrame> {
    if sorts.is_empty() {
        return Ok(df);
    }

    let arrow_schema = df.schema().as_arrow().clone();
    let mut sort_exprs = Vec::with_capacity(columns.len());
    let mut seen_cols = std::collections::HashSet::with_capacity(sorts.len());

    for spec in sorts {
        let _ = find_column(columns, &spec.column)?;
        let field = arrow_schema
            .field_with_name(&spec.column)
            .with_context(|| format!("unknown sort column '{}'", spec.column))?;
        if !is_sortable_arrow_type(field.data_type()) {
            anyhow::bail!(
                "column '{}' of type {} cannot be sorted",
                spec.column,
                field.data_type()
            );
        }
        let asc = matches!(spec.direction, SortDirection::Asc);
        sort_exprs.push(SortExpr::new(column_expr(&spec.column), asc, false));
        seen_cols.insert(spec.column.as_str());
    }

    // Deterministic tie-breaker: append remaining sortable columns in schema order.
    for col_schema in columns {
        if seen_cols.contains(col_schema.name.as_str()) {
            continue;
        }
        if let Ok(field) = arrow_schema.field_with_name(&col_schema.name) {
            if is_sortable_arrow_type(field.data_type()) {
                sort_exprs.push(SortExpr::new(column_expr(&col_schema.name), true, false));
            }
        }
    }

    df = df.sort(sort_exprs).context("failed to sort dataset")?;
    Ok(df)
}

/// Computes a canonical cache key for a filter combination so count and profile caches
/// reuse work when only pagination offset or sort order changes.
pub fn compute_filter_key(
    filter_sql: Option<&str>,
    search: Option<&str>,
    column_filters: &[ColumnFilter],
) -> String {
    let f_sql = filter_sql.map(str::trim).unwrap_or("");
    let s_str = search.map(str::trim).unwrap_or("");
    let cf_json = serde_json::to_string(column_filters).unwrap_or_default();
    format!("sql={f_sql}\0search={s_str}\0cf={cf_json}")
}
