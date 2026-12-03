use anyhow::{anyhow, Result};
use datafusion::arrow::array::{
    Array, BinaryArray, BinaryViewArray, BooleanArray, Decimal128Array, Decimal256Array,
    DictionaryArray, FixedSizeBinaryArray, Float16Array, Float32Array, Float64Array, Int16Array,
    Int32Array, Int64Array, Int8Array, LargeBinaryArray, LargeStringArray, StringArray,
    StringViewArray, UInt16Array, UInt32Array, UInt64Array, UInt8Array,
};
use datafusion::arrow::datatypes::{
    DataType, Int16Type, Int32Type, Int64Type, Int8Type, TimeUnit, UInt16Type, UInt32Type,
    UInt64Type, UInt8Type,
};
use datafusion::arrow::util::display::array_value_to_string;

use crate::contracts::CellValue;

const TEXT_TRUNCATE_CHARS: usize = 256;
const BINARY_PREVIEW_BYTES: usize = 64;

fn float_to_cell(v: f64) -> CellValue {
    if v.is_nan() {
        CellValue::Nan
    } else if v.is_infinite() {
        if v.is_sign_positive() {
            CellValue::Inf
        } else {
            CellValue::NegInf
        }
    } else {
        CellValue::Float64 { value: v }
    }
}

fn truncate_text(s: &str, truncate: bool) -> (String, bool, Option<u64>) {
    if !truncate {
        return (s.to_string(), false, None);
    }
    if let Some((byte_idx, _)) = s.char_indices().nth(TEXT_TRUNCATE_CHARS) {
        (s[..byte_idx].to_string(), true, Some(s.len() as u64))
    } else {
        (s.to_string(), false, None)
    }
}

fn format_binary_cell(bytes: &[u8], truncate: bool) -> CellValue {
    let total_len = bytes.len() as u64;
    let is_truncated = truncate && bytes.len() > BINARY_PREVIEW_BYTES;
    let slice = if is_truncated {
        &bytes[..BINARY_PREVIEW_BYTES]
    } else {
        bytes
    };
    let mut preview = String::with_capacity(slice.len() * 2 + 2);
    preview.push_str("0x");
    for b in slice {
        use std::fmt::Write as _;
        let _ = write!(preview, "{b:02x}");
    }
    CellValue::Binary {
        preview,
        byte_length: total_len,
        is_truncated,
    }
}

fn time_unit_label(unit: &TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Second => "s",
        TimeUnit::Millisecond => "ms",
        TimeUnit::Microsecond => "us",
        TimeUnit::Nanosecond => "ns",
    }
}

pub fn array_cell_to_value(array: &dyn Array, row: usize, truncate: bool) -> Result<CellValue> {
    if row >= array.len() {
        anyhow::bail!(
            "row index {row} out of bounds for array len {}",
            array.len()
        );
    }
    if array.is_null(row) {
        return Ok(CellValue::Null);
    }

    match array.data_type() {
        DataType::Null => Ok(CellValue::Null),
        DataType::Boolean => {
            let arr = array
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| anyhow!("expected BooleanArray"))?;
            Ok(CellValue::Bool {
                value: arr.value(row),
            })
        }
        DataType::Float16 => {
            let arr = array
                .as_any()
                .downcast_ref::<Float16Array>()
                .ok_or_else(|| anyhow!("expected Float16Array"))?;
            Ok(float_to_cell(f64::from(arr.value(row))))
        }
        DataType::Float32 => {
            let arr = array
                .as_any()
                .downcast_ref::<Float32Array>()
                .ok_or_else(|| anyhow!("expected Float32Array"))?;
            Ok(float_to_cell(f64::from(arr.value(row))))
        }
        DataType::Float64 => {
            let arr = array
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| anyhow!("expected Float64Array"))?;
            Ok(float_to_cell(arr.value(row)))
        }
        DataType::Int8 => {
            let arr = array
                .as_any()
                .downcast_ref::<Int8Array>()
                .ok_or_else(|| anyhow!("expected Int8Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::Int16 => {
            let arr = array
                .as_any()
                .downcast_ref::<Int16Array>()
                .ok_or_else(|| anyhow!("expected Int16Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::Int32 => {
            let arr = array
                .as_any()
                .downcast_ref::<Int32Array>()
                .ok_or_else(|| anyhow!("expected Int32Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::Int64 => {
            let arr = array
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| anyhow!("expected Int64Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::UInt8 => {
            let arr = array
                .as_any()
                .downcast_ref::<UInt8Array>()
                .ok_or_else(|| anyhow!("expected UInt8Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::UInt16 => {
            let arr = array
                .as_any()
                .downcast_ref::<UInt16Array>()
                .ok_or_else(|| anyhow!("expected UInt16Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::UInt32 => {
            let arr = array
                .as_any()
                .downcast_ref::<UInt32Array>()
                .ok_or_else(|| anyhow!("expected UInt32Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::UInt64 => {
            let arr = array
                .as_any()
                .downcast_ref::<UInt64Array>()
                .ok_or_else(|| anyhow!("expected UInt64Array"))?;
            Ok(CellValue::Int64 {
                value: arr.value(row).to_string(),
            })
        }
        DataType::Decimal128(_, _) => {
            let arr = array
                .as_any()
                .downcast_ref::<Decimal128Array>()
                .ok_or_else(|| anyhow!("expected Decimal128Array"))?;
            Ok(CellValue::Decimal {
                value: arr.value_as_string(row),
            })
        }
        DataType::Decimal256(_, _) => {
            let arr = array
                .as_any()
                .downcast_ref::<Decimal256Array>()
                .ok_or_else(|| anyhow!("expected Decimal256Array"))?;
            Ok(CellValue::Decimal {
                value: arr.value_as_string(row),
            })
        }
        DataType::Timestamp(unit, tz) => {
            let formatted = array_value_to_string(array, row)
                .map_err(|e| anyhow!("failed to format timestamp: {e}"))?;
            Ok(CellValue::Timestamp {
                value: formatted,
                unit: time_unit_label(unit).to_string(),
                timezone: tz.as_deref().map(str::to_string),
            })
        }
        DataType::Utf8 => {
            let arr = array
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| anyhow!("expected StringArray"))?;
            let (value, is_truncated, full_byte_length) = truncate_text(arr.value(row), truncate);
            Ok(CellValue::String {
                value,
                is_truncated,
                full_byte_length,
            })
        }
        DataType::LargeUtf8 => {
            let arr = array
                .as_any()
                .downcast_ref::<LargeStringArray>()
                .ok_or_else(|| anyhow!("expected LargeStringArray"))?;
            let (value, is_truncated, full_byte_length) = truncate_text(arr.value(row), truncate);
            Ok(CellValue::String {
                value,
                is_truncated,
                full_byte_length,
            })
        }
        DataType::Utf8View => {
            let arr = array
                .as_any()
                .downcast_ref::<StringViewArray>()
                .ok_or_else(|| anyhow!("expected StringViewArray"))?;
            let (value, is_truncated, full_byte_length) = truncate_text(arr.value(row), truncate);
            Ok(CellValue::String {
                value,
                is_truncated,
                full_byte_length,
            })
        }
        DataType::Binary => {
            let arr = array
                .as_any()
                .downcast_ref::<BinaryArray>()
                .ok_or_else(|| anyhow!("expected BinaryArray"))?;
            Ok(format_binary_cell(arr.value(row), truncate))
        }
        DataType::LargeBinary => {
            let arr = array
                .as_any()
                .downcast_ref::<LargeBinaryArray>()
                .ok_or_else(|| anyhow!("expected LargeBinaryArray"))?;
            Ok(format_binary_cell(arr.value(row), truncate))
        }
        DataType::BinaryView => {
            let arr = array
                .as_any()
                .downcast_ref::<BinaryViewArray>()
                .ok_or_else(|| anyhow!("expected BinaryViewArray"))?;
            Ok(format_binary_cell(arr.value(row), truncate))
        }
        DataType::FixedSizeBinary(_) => {
            let arr = array
                .as_any()
                .downcast_ref::<FixedSizeBinaryArray>()
                .ok_or_else(|| anyhow!("expected FixedSizeBinaryArray"))?;
            Ok(format_binary_cell(arr.value(row), truncate))
        }
        DataType::Dictionary(key_type, _) => unwrap_dict_cell(array, key_type, row, truncate),
        _ => {
            let formatted = array_value_to_string(array, row)
                .map_err(|e| anyhow!("failed to format Arrow value: {e}"))?;
            let (value, is_truncated, full_byte_length) = truncate_text(&formatted, truncate);
            Ok(CellValue::Other {
                value,
                is_truncated,
                full_byte_length,
            })
        }
    }
}

fn unwrap_dict_cell(
    array: &dyn Array,
    key_type: &DataType,
    row: usize,
    truncate: bool,
) -> Result<CellValue> {
    macro_rules! dict_lookup {
        ($kty:ty) => {{
            let dict = array
                .as_any()
                .downcast_ref::<DictionaryArray<$kty>>()
                .ok_or_else(|| anyhow!("expected DictionaryArray"))?;
            let key = dict.keys().value(row) as usize;
            return array_cell_to_value(dict.values().as_ref(), key, truncate);
        }};
    }

    match key_type {
        DataType::Int8 => dict_lookup!(Int8Type),
        DataType::Int16 => dict_lookup!(Int16Type),
        DataType::Int32 => dict_lookup!(Int32Type),
        DataType::Int64 => dict_lookup!(Int64Type),
        DataType::UInt8 => dict_lookup!(UInt8Type),
        DataType::UInt16 => dict_lookup!(UInt16Type),
        DataType::UInt32 => dict_lookup!(UInt32Type),
        DataType::UInt64 => dict_lookup!(UInt64Type),
        _ => {
            let formatted = array_value_to_string(array, row)
                .map_err(|e| anyhow!("failed to format dictionary value: {e}"))?;
            let (value, is_truncated, full_byte_length) = truncate_text(&formatted, truncate);
            Ok(CellValue::Other {
                value,
                is_truncated,
                full_byte_length,
            })
        }
    }
}
