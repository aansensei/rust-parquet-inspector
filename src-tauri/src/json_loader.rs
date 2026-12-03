use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{anyhow, Context, Result};

use crate::state::TempFileGuard;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);
const MAX_SINGLE_OBJECT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonKind {
    Array,
    Ndjson,
}

/// Inspects the first non-whitespace byte of a JSON file (skipping an optional UTF-8 BOM)
/// to determine whether it is a JSON array (`[`) or NDJSON (`{`).
pub fn inspect_json_kind(path: &Path) -> Result<JsonKind> {
    let mut file = File::open(path)
        .with_context(|| format!("failed to open JSON file '{}'", path.display()))?;
    let mut buf = [0u8; 4096];
    let mut checked_bom = false;

    loop {
        let n = file
            .read(&mut buf)
            .with_context(|| format!("failed to read JSON file '{}'", path.display()))?;
        if n == 0 {
            anyhow::bail!("JSON file is empty");
        }

        let mut slice = &buf[..n];
        if !checked_bom {
            checked_bom = true;
            if slice.starts_with(&[0xEF, 0xBB, 0xBF]) {
                slice = &slice[3..];
            }
        }

        for &b in slice {
            if b.is_ascii_whitespace() {
                continue;
            }
            return match b {
                b'[' => Ok(JsonKind::Array),
                b'{' => Ok(JsonKind::Ndjson),
                _ => Err(anyhow!(
                    "JSON file must start with '[' (JSON array) or '{{' (NDJSON)"
                )),
            };
        }
    }
}

/// Validates that an NDJSON/JSONL file has at least one non-whitespace byte and starts with '{'.
pub fn validate_ndjson_file(path: &Path) -> Result<()> {
    match inspect_json_kind(path)? {
        JsonKind::Ndjson => Ok(()),
        JsonKind::Array => Err(anyhow!(
            "NDJSON/JSONL file starts with '['; expected newline-delimited JSON objects"
        )),
    }
}

/// Streams a JSON array of objects (`[{...}, ...]`) into a temporary NDJSON file in bounded
/// memory (one object at a time). Returns a `TempFileGuard` that deletes the temp file on drop.
pub fn stream_array_to_ndjson(source_path: &Path) -> Result<TempFileGuard> {
    let file = File::open(source_path)
        .with_context(|| format!("failed to open JSON array file '{}'", source_path.display()))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = std::env::temp_dir().join(format!(
        "chroniclegrid_{}_{}.ndjson",
        std::process::id(),
        seq
    ));

    let out_file = File::create(&temp_path).with_context(|| {
        format!(
            "failed to create temporary NDJSON '{}'",
            temp_path.display()
        )
    })?;
    let guard = TempFileGuard {
        path: temp_path.clone(),
    };
    let mut writer = BufWriter::with_capacity(64 * 1024, out_file);

    let mut byte_iter = BufByteIter::new(&mut reader);

    // Skip optional UTF-8 BOM and leading whitespace, then consume '['.
    let first =
        next_non_ws_skip_bom(&mut byte_iter)?.ok_or_else(|| anyhow!("JSON array file is empty"))?;
    if first != b'[' {
        anyhow::bail!("expected '[' at start of JSON array");
    }

    let mut obj_buf: Vec<u8> = Vec::with_capacity(1024);
    let mut row_count: u64 = 0;

    loop {
        let Some(next) = next_non_ws(&mut byte_iter)? else {
            anyhow::bail!("unexpected end of file while reading JSON array");
        };

        if next == b']' {
            break;
        }

        if next != b'{' {
            anyhow::bail!("JSON array elements must be JSON objects starting with '{{'");
        }

        obj_buf.clear();
        obj_buf.push(b'{');
        read_balanced_object(&mut byte_iter, &mut obj_buf)?;

        let value: serde_json::Value = serde_json::from_slice(&obj_buf)
            .with_context(|| format!("malformed JSON object at array index {row_count}"))?;
        serde_json::to_writer(&mut writer, &value)
            .context("failed to write converted NDJSON record")?;
        writer
            .write_all(b"\n")
            .context("failed to write NDJSON newline")?;

        row_count += 1;

        match next_non_ws(&mut byte_iter)? {
            Some(b',') => continue,
            Some(b']') => break,
            Some(other) => {
                anyhow::bail!(
                    "expected ',' or ']' after JSON object at index {row_count}, found byte 0x{other:02x}"
                );
            }
            None => anyhow::bail!("unterminated JSON array (missing closing ']')"),
        }
    }

    // Ensure only whitespace follows the closing ']'.
    if let Some(trailing) = next_non_ws(&mut byte_iter)? {
        anyhow::bail!("unexpected trailing content after JSON array (byte 0x{trailing:02x})");
    }

    if row_count == 0 {
        anyhow::bail!("JSON array is empty (0 records)");
    }

    writer
        .flush()
        .context("failed to flush temporary NDJSON file")?;
    drop(writer);

    // Ensure file metadata is visible on disk before DataFusion opens it.
    let _ = fs::metadata(&guard.path)?;
    Ok(guard)
}

struct BufByteIter<'a, R: BufRead> {
    reader: &'a mut R,
}

impl<'a, R: BufRead> BufByteIter<'a, R> {
    fn new(reader: &'a mut R) -> Self {
        Self { reader }
    }

    fn next_byte(&mut self) -> Result<Option<u8>> {
        let buf = self
            .reader
            .fill_buf()
            .context("I/O error while reading JSON")?;
        if buf.is_empty() {
            return Ok(None);
        }
        let b = buf[0];
        self.reader.consume(1);
        Ok(Some(b))
    }
}

fn next_non_ws_skip_bom<R: BufRead>(bytes: &mut BufByteIter<'_, R>) -> Result<Option<u8>> {
    let mut pos = 0usize;
    let mut bom = [0u8; 3];
    while pos < 3 {
        match bytes.next_byte()? {
            Some(b) => {
                if pos == 0 && b != 0xEF {
                    if !b.is_ascii_whitespace() {
                        return Ok(Some(b));
                    }
                    return next_non_ws(bytes);
                }
                bom[pos] = b;
                pos += 1;
                if pos == 3 && bom != [0xEF, 0xBB, 0xBF] {
                    for &prev in &bom {
                        if !prev.is_ascii_whitespace() {
                            return Ok(Some(prev));
                        }
                    }
                    return next_non_ws(bytes);
                }
            }
            None => {
                for &prev in &bom[..pos] {
                    if !prev.is_ascii_whitespace() {
                        return Ok(Some(prev));
                    }
                }
                return Ok(None);
            }
        }
    }
    next_non_ws(bytes)
}

fn next_non_ws<R: BufRead>(bytes: &mut BufByteIter<'_, R>) -> Result<Option<u8>> {
    while let Some(b) = bytes.next_byte()? {
        if !b.is_ascii_whitespace() {
            return Ok(Some(b));
        }
    }
    Ok(None)
}

fn read_balanced_object<R: BufRead>(
    bytes: &mut BufByteIter<'_, R>,
    out: &mut Vec<u8>,
) -> Result<()> {
    let mut depth: usize = 1;
    let mut in_string = false;
    let mut escaped = false;

    while let Some(b) = bytes.next_byte()? {
        if out.len() >= MAX_SINGLE_OBJECT_BYTES {
            anyhow::bail!("JSON object exceeds 64 MiB single-record limit");
        }
        out.push(b);

        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }

    anyhow::bail!("unterminated JSON object (missing closing '}}')")
}
