//! Things the user hands to Nexo (Phase D, M26/M27; cross-platform M64/M67/M68): the text
//! selected in another app, a document they choose, or a file they find with
//! Search. Each needs its own switch in Awareness & System: Applications for
//! the selection, Files & Folders for documents. Text is read on the Mac by
//! the helper `nexonic-see` (Accessibility, PDFKit, AppKit); nothing is sent
//! until the user sends it, and uploaded copies are deleted right after.

use std::collections::VecDeque;
use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

use nexonic_permissions::Capability;
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, State};

use crate::see::{allowed, helper_path, run_helper};
use crate::AppState;

const MAX_UPLOAD: usize = 60 * 1024 * 1024;
const MAX_RESULTS: usize = 25;

/// Text the user chose to give them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextText {
    /// Shown on the message, e.g. "Selection · Safari — Docs" or "File · plan.pdf".
    pub label: String,
    pub text: String,
    pub truncated: bool,
    /// Camera only: a small JPEG for the user's eyes; never stored or sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Line {
    Selection {
        app: String,
        title: String,
        text: String,
        truncated: bool,
    },
    File {
        name: String,
        text: String,
        truncated: bool,
        pages: Option<u32>,
    },
    Camera {
        text: String,
        truncated: bool,
        preview: String,
    },
    Error {
        message: String,
    },
}

/// Reads the helper's answer for `selection`, `read` or `camera`.
pub fn parse_context(output: &str) -> Result<ContextText, String> {
    for line in output.lines() {
        match serde_json::from_str::<Line>(line.trim()) {
            Ok(Line::Selection {
                app,
                title,
                text,
                truncated,
            }) => {
                let label = if title.is_empty() {
                    format!("Selection · {app}")
                } else {
                    format!("Selection · {app} — {title}")
                };
                return Ok(ContextText {
                    label,
                    text,
                    truncated,
                    preview: None,
                });
            }
            Ok(Line::File {
                name,
                text,
                truncated,
                pages,
            }) => {
                let label = match pages {
                    Some(n) if n > 0 => format!(
                        "File · {name} · {n} {}",
                        if n == 1 { "page" } else { "pages" }
                    ),
                    _ => format!("File · {name}"),
                };
                return Ok(ContextText {
                    label,
                    text,
                    truncated,
                    preview: None,
                });
            }
            Ok(Line::Camera {
                text,
                truncated,
                preview,
            }) => {
                if !preview.is_empty() && !preview.starts_with("data:image/jpeg;base64,") {
                    return Err("The camera helper returned an unexpected picture.".into());
                }
                return Ok(ContextText {
                    label: "Camera · photo".into(),
                    text,
                    truncated,
                    preview: (!preview.is_empty()).then_some(preview),
                });
            }
            Ok(Line::Error { message }) => return Err(message),
            Err(_) => continue,
        }
    }
    Err("The helper did not answer.".into())
}

/// Plain-text formats that Rust extracts natively on all operating systems.
fn is_plain_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "markdown" | "csv" | "tsv" | "json" | "log" | "xml" | "yaml" | "yml"
    )
}

fn clip_text(s: &str, max_chars: usize) -> (String, bool) {
    let mut out = String::new();
    let mut chars = s.chars();
    for _ in 0..max_chars {
        match chars.next() {
            Some(c) => out.push(c),
            None => return (out, false),
        }
    }
    let truncated = chars.next().is_some();
    (out, truncated)
}

/// One byte of a `\'xx` escape in the usual Windows (cp1252) code page.
fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[usize::from(b - 0x80)],
        _ => char::from(b),
    }
}

/// Minimal pure-Rust RTF text extractor (skips font/style/info destination groups).
/// Letters outside English arrive as `\uNNNN` followed by a stand-in for old readers
/// (`\ucN` says how many characters to skip), so Urdu and Arabic documents read right.
fn strip_rtf(raw: &str) -> String {
    let mut out: Vec<u16> = Vec::with_capacity(raw.len() / 3);
    let push = |out: &mut Vec<u16>, c: char| {
        let mut buf = [0u16; 2];
        out.extend_from_slice(c.encode_utf16(&mut buf));
    };
    let mut skip_depth: Option<usize> = None;
    // `\uc` value of every open group.
    let mut stand_ins: Vec<usize> = vec![1];
    let mut pending_skip = 0usize;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let depth = stand_ins.len();
        match bytes[i] {
            b'{' => {
                i += 1;
                pending_skip = 0;
                stand_ins.push(stand_ins.last().copied().unwrap_or(1));
                let rest = &bytes[i..];
                let hidden = [
                    &b"\\*"[..],
                    b"\\fonttbl",
                    b"\\colortbl",
                    b"\\stylesheet",
                    b"\\info",
                    b"\\pict",
                    b"\\object",
                ];
                if skip_depth.is_none() && hidden.iter().any(|h| rest.starts_with(h)) {
                    skip_depth = Some(depth + 1);
                }
            }
            b'}' => {
                i += 1;
                pending_skip = 0;
                if skip_depth == Some(depth) {
                    skip_depth = None;
                }
                if depth > 1 {
                    stand_ins.pop();
                }
            }
            b'\\' => {
                i += 1;
                let Some(&next) = bytes.get(i) else { break };
                let shown = skip_depth.is_none();
                match next {
                    b'\\' | b'{' | b'}' => {
                        i += 1;
                        if pending_skip > 0 {
                            pending_skip -= 1;
                        } else if shown {
                            push(&mut out, char::from(next));
                        }
                    }
                    b'\'' => {
                        let hex = bytes
                            .get(i + 1..i + 3)
                            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
                            .and_then(|h| std::str::from_utf8(h).ok())
                            .and_then(|h| u8::from_str_radix(h, 16).ok());
                        i += if hex.is_some() { 3 } else { 1 };
                        if pending_skip > 0 {
                            pending_skip -= 1;
                        } else if let Some(b) = hex.filter(|b| shown && *b >= 0x20) {
                            push(&mut out, cp1252(b));
                        }
                    }
                    b'\r' | b'\n' => {
                        i += 1;
                        if shown {
                            push(&mut out, '\n');
                        }
                    }
                    b'~' => {
                        i += 1;
                        if shown {
                            push(&mut out, ' ');
                        }
                    }
                    _ if next.is_ascii_alphabetic() => {
                        let start = i;
                        while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                            i += 1;
                        }
                        let word = &bytes[start..i];
                        let num = i;
                        if bytes.get(i) == Some(&b'-') {
                            i += 1;
                        }
                        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                            i += 1;
                        }
                        let value: Option<i32> = raw.get(num..i).and_then(|n| n.parse().ok());
                        if bytes.get(i) == Some(&b' ') {
                            i += 1;
                        }
                        match (word, value) {
                            (b"uc", Some(n)) => {
                                if let Some(top) = stand_ins.last_mut() {
                                    *top = n.clamp(0, 8) as usize;
                                }
                            }
                            (b"u", Some(n)) => {
                                // Signed 16-bit; characters beyond that come as a pair.
                                if shown {
                                    out.push(n as u16);
                                }
                                pending_skip = stand_ins.last().copied().unwrap_or(1);
                            }
                            (b"par" | b"line", _) if shown => push(&mut out, '\n'),
                            (b"tab", _) if shown => push(&mut out, '\t'),
                            _ => {}
                        }
                    }
                    // Any other control symbol (`\-`, `\_`, …) shows nothing.
                    _ => i += raw[i..].chars().next().map_or(1, char::len_utf8),
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                let Some(ch) = raw.get(i..).and_then(|r| r.chars().next()) else {
                    i += 1;
                    continue;
                };
                i += ch.len_utf8();
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else if skip_depth.is_none() {
                    push(&mut out, ch);
                }
            }
        }
    }
    String::from_utf16_lossy(&out)
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Minimal pure-Rust ZIP reader + XML extractor for Word (`.docx`) and OpenDocument (`.odt`).
const MAX_ZIP_XML: usize = 16 * 1024 * 1024;

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2)
        .and_then(|s| s.try_into().ok())
        .map(u16::from_le_bytes)
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
}

fn extract_zip_entry(bytes: &[u8], entry_name: &str) -> Result<Vec<u8>, String> {
    if bytes.len() < 22 {
        return Err("Document archive is empty or damaged.".into());
    }
    let min_eocd = bytes.len().saturating_sub(65_557);
    let eocd = (min_eocd..=bytes.len() - 22)
        .rev()
        .find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| "Document archive directory was not found.".to_string())?;
    let total_entries = le_u16(bytes, eocd + 10).ok_or("Bad archive header")? as usize;
    let cd_offset = le_u32(bytes, eocd + 16).ok_or("Bad archive header")? as usize;
    let cd_size = le_u32(bytes, eocd + 12).ok_or("Bad archive header")? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= eocd)
        .ok_or_else(|| "Document archive directory is out of bounds.".to_string())?;

    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos.checked_add(46).filter(|&end| end <= cd_end).is_none()
            || bytes[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02]
        {
            break;
        }
        let method = le_u16(bytes, pos + 10).ok_or("Bad archive entry")?;
        let comp_size = le_u32(bytes, pos + 20).ok_or("Bad archive entry")? as usize;
        let uncomp_size = le_u32(bytes, pos + 24).ok_or("Bad archive entry")? as usize;
        let name_len = le_u16(bytes, pos + 28).ok_or("Bad archive entry")? as usize;
        let extra_len = le_u16(bytes, pos + 30).ok_or("Bad archive entry")? as usize;
        let comment_len = le_u16(bytes, pos + 32).ok_or("Bad archive entry")? as usize;
        let local_off = le_u32(bytes, pos + 42).ok_or("Bad archive entry")? as usize;

        let name_start = pos
            .checked_add(46)
            .ok_or_else(|| "Archive offset overflow.".to_string())?;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| "Archive offset overflow.".to_string())?;
        let next = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| "Archive offset overflow.".to_string())?;
        if next > cd_end {
            break;
        }
        let name = std::str::from_utf8(&bytes[name_start..name_end]).unwrap_or("");
        if name == entry_name {
            if uncomp_size > MAX_ZIP_XML
                || local_off
                    .checked_add(30)
                    .filter(|&end| end <= bytes.len())
                    .is_none()
            {
                return Err("Document body is too large or malformed.".into());
            }
            if bytes[local_off..local_off + 4] != [0x50, 0x4b, 0x03, 0x04] {
                return Err("Bad local file header inside document.".into());
            }
            let l_name_len = le_u16(bytes, local_off + 26).ok_or("Bad local entry")? as usize;
            let l_extra_len = le_u16(bytes, local_off + 28).ok_or("Bad local entry")? as usize;
            let data_start = local_off
                .checked_add(30)
                .and_then(|v| v.checked_add(l_name_len))
                .and_then(|v| v.checked_add(l_extra_len))
                .ok_or_else(|| "Archive local header offset overflow.".to_string())?;
            let data_end = data_start
                .checked_add(comp_size)
                .filter(|&end| end <= bytes.len())
                .ok_or_else(|| "Compressed document entry extends past EOF.".to_string())?;
            let payload = &bytes[data_start..data_end];
            return match method {
                0 => {
                    if payload.len() > MAX_ZIP_XML {
                        Err("Document body exceeds 16 MB limit.".into())
                    } else {
                        Ok(payload.to_vec())
                    }
                }
                8 => {
                    let mut out = Vec::with_capacity(uncomp_size.min(64 * 1024));
                    let decoder = flate2::read::DeflateDecoder::new(payload);
                    decoder
                        .take((MAX_ZIP_XML + 1) as u64)
                        .read_to_end(&mut out)
                        .map_err(|e| format!("Could not decompress document body: {e}"))?;
                    if out.len() > MAX_ZIP_XML {
                        return Err("Document body exceeds 16 MB limit.".into());
                    }
                    Ok(out)
                }
                _ => Err("Unsupported compression inside document archive.".into()),
            };
        }
        pos = next;
    }
    Err("Could not find the text body inside that document.".into())
}

pub(crate) fn extract_ooxml_or_odf_text(bytes: &[u8], is_docx: bool) -> Result<String, String> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let entry = if is_docx {
        "word/document.xml"
    } else {
        "content.xml"
    };
    let xml_bytes = extract_zip_entry(bytes, entry)?;
    let xml = String::from_utf8_lossy(&xml_bytes);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);

    let mut out = String::new();
    let mut collect_text = !is_docx;
    let mut odt_text_depth = 0usize;
    let mut skip_depth = 0usize;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name = e.name();
                let local_name = name.local_name();
                let local = local_name.as_ref();
                if skip_depth > 0 {
                    skip_depth += 1;
                } else if is_docx {
                    match local {
                        "t" | "instrText" => collect_text = true,
                        "delText" => skip_depth = 1,
                        "tab" => out.push('\t'),
                        "br" | "cr" => out.push('\n'),
                        _ => {}
                    }
                } else {
                    match local {
                        "annotation" | "note" => skip_depth = 1,
                        "p" | "h" => odt_text_depth += 1,
                        "tab" if odt_text_depth > 0 => out.push('\t'),
                        "s" if odt_text_depth > 0 => out.push(' '),
                        "line-break" if odt_text_depth > 0 => out.push('\n'),
                        _ => {}
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                if skip_depth == 0 {
                    match e.name().local_name().as_ref() {
                        "tab" if is_docx || odt_text_depth > 0 => out.push('\t'),
                        "br" | "cr" | "line-break" if is_docx || odt_text_depth > 0 => {
                            out.push('\n')
                        }
                        "s" if !is_docx && odt_text_depth > 0 => out.push(' '),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name = e.name();
                let local_name = name.local_name();
                let local = local_name.as_ref();
                if skip_depth > 0 {
                    skip_depth -= 1;
                } else if is_docx {
                    match local {
                        "t" | "instrText" => collect_text = false,
                        "tc" => {
                            if !out.ends_with(['\n', '\t']) {
                                out.push('\t');
                            }
                        }
                        "p" | "tr" => {
                            if out.ends_with('\t') {
                                out.pop();
                            }
                            if !out.ends_with('\n') && !out.is_empty() {
                                out.push('\n');
                            }
                        }
                        _ => {}
                    }
                } else if matches!(local, "p" | "h") {
                    odt_text_depth = odt_text_depth.saturating_sub(1);
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                }
            }
            Ok(Event::Text(e)) => {
                if skip_depth == 0
                    && ((is_docx && collect_text) || (!is_docx && odt_text_depth > 0))
                {
                    out.push_str(&decode_entities(e.as_ref()));
                }
            }
            // "R&amp;D": the reader hands over what stands for a sign on its own.
            Ok(Event::GeneralRef(e)) => {
                if skip_depth == 0
                    && ((is_docx && collect_text) || (!is_docx && odt_text_depth > 0))
                {
                    out.push_str(&decode_entities(&format!("&{};", e.as_ref())));
                }
            }
            Ok(Event::CData(e)) => {
                if skip_depth == 0
                    && ((is_docx && collect_text) || (!is_docx && odt_text_depth > 0))
                {
                    out.push_str(e.as_ref());
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Document XML could not be parsed: {e}")),
            _ => {}
        }
    }

    Ok(out
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string())
}

/// Decodes PDF literal byte buffer into readable Unicode text (UTF-16BE BOM or Latin-1).
fn decode_pdf_bytes(raw: &[u8]) -> String {
    if raw.starts_with(&[0xFE, 0xFF]) && raw.len() >= 4 {
        let units: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units)
            .chars()
            .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
            .collect();
    }
    raw.iter()
        .map(|&b| b as char)
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// Parses a PDF literal string `(...)` starting after the opening `(`.
fn parse_pdf_literal(data: &[u8], pos: &mut usize) -> String {
    let mut raw = Vec::new();
    let mut depth = 1usize;
    while *pos < data.len() {
        let b = data[*pos];
        *pos += 1;
        match b {
            b'\\' if *pos < data.len() => {
                let esc = data[*pos];
                *pos += 1;
                match esc {
                    b'n' => raw.push(b'\n'),
                    b'r' => raw.push(b'\r'),
                    b't' => raw.push(b'\t'),
                    b'b' => raw.push(0x08),
                    b'f' => raw.push(0x0c),
                    b'(' | b')' | b'\\' => raw.push(esc),
                    b'\r' => {
                        if data.get(*pos) == Some(&b'\n') {
                            *pos += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut val = esc - b'0';
                        for _ in 0..2 {
                            if let Some(&d @ b'0'..=b'7') = data.get(*pos) {
                                val = val.wrapping_mul(8).wrapping_add(d - b'0');
                                *pos += 1;
                            } else {
                                break;
                            }
                        }
                        raw.push(val);
                    }
                    other => raw.push(other),
                }
            }
            b'(' => {
                depth += 1;
                raw.push(b'(');
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                raw.push(b')');
            }
            other => raw.push(other),
        }
    }
    decode_pdf_bytes(&raw)
}

/// Parses a PDF hex string `<...>` starting after `<` (caller checks it is not `<<`).
fn parse_pdf_hex(data: &[u8], pos: &mut usize) -> String {
    let mut nibbles = Vec::new();
    while *pos < data.len() {
        let b = data[*pos];
        *pos += 1;
        if b == b'>' {
            break;
        }
        if !b.is_ascii_whitespace() {
            let v = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => continue,
            };
            nibbles.push(v);
        }
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(0);
    }
    let bytes: Vec<u8> = nibbles
        .chunks_exact(2)
        .map(|c| (c[0] << 4) | c[1])
        .collect();
    decode_pdf_bytes(&bytes)
}

fn push_pdf_text_line(out: &mut String, line: &str) {
    let cleaned = line.trim();
    if cleaned.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(cleaned);
}

fn parse_pdf_content_stream(data: &[u8], out: &mut String) {
    let mut pos = 0usize;
    let mut pending_str: Option<String> = None;
    let mut in_text = false;
    let mut line = String::new();

    while pos < data.len() {
        let b = data[pos];
        if b.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        if b == b'%' {
            while pos < data.len() && data[pos] != b'\n' && data[pos] != b'\r' {
                pos += 1;
            }
            continue;
        }
        if b == b'(' {
            pos += 1;
            pending_str = Some(parse_pdf_literal(data, &mut pos));
            continue;
        }
        if b == b'<' {
            if data.get(pos + 1) == Some(&b'<') {
                pos += 2;
                continue;
            }
            pos += 1;
            pending_str = Some(parse_pdf_hex(data, &mut pos));
            continue;
        }
        if b == b'[' {
            pos += 1;
            let mut arr_text = String::new();
            let mut num_buf = String::new();
            while pos < data.len() && data[pos] != b']' {
                let ab = data[pos];
                if ab == b'(' {
                    if let Ok(kern) = num_buf.trim().parse::<f32>() {
                        if kern <= -120.0 && !arr_text.is_empty() && !arr_text.ends_with(' ') {
                            arr_text.push(' ');
                        }
                    }
                    num_buf.clear();
                    pos += 1;
                    arr_text.push_str(&parse_pdf_literal(data, &mut pos));
                } else if ab == b'<' && data.get(pos + 1) != Some(&b'<') {
                    if let Ok(kern) = num_buf.trim().parse::<f32>() {
                        if kern <= -120.0 && !arr_text.is_empty() && !arr_text.ends_with(' ') {
                            arr_text.push(' ');
                        }
                    }
                    num_buf.clear();
                    pos += 1;
                    arr_text.push_str(&parse_pdf_hex(data, &mut pos));
                } else if ab.is_ascii_digit() || ab == b'-' || ab == b'+' || ab == b'.' {
                    num_buf.push(ab as char);
                    pos += 1;
                } else {
                    pos += 1;
                }
            }
            if data.get(pos) == Some(&b']') {
                pos += 1;
            }
            pending_str = Some(arr_text);
            continue;
        }
        if b == b'/' || b == b'>' || b == b']' {
            pos += 1;
            continue;
        }
        let start = pos;
        while pos < data.len()
            && !data[pos].is_ascii_whitespace()
            && !matches!(
                data[pos],
                b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'/' | b'%'
            )
        {
            pos += 1;
        }
        let tok = &data[start..pos];
        match tok {
            b"BT" => {
                in_text = true;
            }
            b"ET" => {
                push_pdf_text_line(out, &line);
                line.clear();
                in_text = false;
                pending_str = None;
            }
            b"Tj" | b"TJ" if in_text => {
                if let Some(s) = pending_str.take() {
                    line.push_str(&s);
                }
            }
            b"'" | b"\"" if in_text => {
                push_pdf_text_line(out, &line);
                line.clear();
                if let Some(s) = pending_str.take() {
                    line.push_str(&s);
                }
            }
            b"T*" | b"Td" | b"TD" | b"Tm"
                if in_text && !line.trim().is_empty() && !line.ends_with([' ', '\n']) =>
            {
                line.push(' ');
            }
            _ => {}
        }
    }
    push_pdf_text_line(out, &line);
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|rel| from + rel)
}

fn extract_pdf_text(bytes: &[u8]) -> Result<String, String> {
    let head = bytes.get(..1024.min(bytes.len())).unwrap_or(bytes);
    if !head.windows(5).any(|w| w == b"%PDF-") {
        return Err("File is not a valid PDF document.".into());
    }
    let mut out = String::new();
    let mut cursor = 0usize;
    while let Some(stream_pos) = find_bytes(bytes, b"stream", cursor) {
        let mut data_start = stream_pos + 6;
        if bytes.get(data_start) == Some(&b'\r') {
            data_start += 1;
        }
        if bytes.get(data_start) == Some(&b'\n') {
            data_start += 1;
        } else {
            cursor = stream_pos + 6;
            continue;
        }
        let Some(end_pos) = find_bytes(bytes, b"endstream", data_start) else {
            break;
        };
        let dict_start = stream_pos.saturating_sub(512);
        let dict = String::from_utf8_lossy(&bytes[dict_start..stream_pos]);
        let skip_binary = dict.contains("/Subtype /Image")
            || dict.contains("/Subtype/Image")
            || dict.contains("/DCTDecode")
            || dict.contains("/JPXDecode")
            || dict.contains("/CCITTFaxDecode")
            || dict.contains("/JBIG2Decode");
        if !skip_binary {
            let mut payload = &bytes[data_start..end_pos];
            if payload.ends_with(b"\r\n") {
                payload = &payload[..payload.len() - 2];
            } else if payload.ends_with(b"\n") || payload.ends_with(b"\r") {
                payload = &payload[..payload.len() - 1];
            }
            if dict.contains("/FlateDecode") {
                let mut decoded = Vec::new();
                let mut decoder =
                    flate2::read::ZlibDecoder::new(payload).take((MAX_ZIP_XML + 1) as u64);
                if decoder.read_to_end(&mut decoded).is_ok() && decoded.len() <= MAX_ZIP_XML {
                    parse_pdf_content_stream(&decoded, &mut out);
                }
            } else if !dict.contains("/Filter")
                || payload
                    .windows(2)
                    .any(|w| w == b"BT" || w == b"Tj" || w == b"TJ")
            {
                parse_pdf_content_stream(payload, &mut out);
            }
        }
        cursor = end_pos + 9;
    }
    Ok(out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Cross-platform pure-Rust document text extraction (used directly on Windows/Linux/Android,
/// and as a fallback when the macOS helper is absent in development builds).
pub fn extract_document_text(name: &str, bytes: &[u8]) -> Result<ContextText, String> {
    let (text, truncated) = clip_text(&whole_document_text(name, bytes)?, MAX_TEXT);
    Ok(ContextText {
        label: format!("File · {name}"),
        text,
        truncated,
        preview: None,
    })
}

/// The whole text of a document, e.g. for the file index.
pub fn whole_document_text(name: &str, bytes: &[u8]) -> Result<String, String> {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let raw_text = if is_plain_text_ext(&ext) {
        String::from_utf8_lossy(bytes)
            .replace("\r\n", "\n")
            .trim()
            .to_string()
    } else if matches!(ext.as_str(), "html" | "htm") {
        let html = String::from_utf8_lossy(bytes);
        let (title, body) = page_text(&html);
        if title.is_empty() {
            body
        } else if body.is_empty() {
            title
        } else {
            let rest = body
                .strip_prefix(&title)
                .map(|tail| tail.trim_start_matches('\n'))
                .unwrap_or(&body);
            if rest.is_empty() {
                title
            } else {
                format!("{title}\n\n{rest}")
            }
        }
    } else if ext == "rtf" {
        let rtf = String::from_utf8_lossy(bytes);
        strip_rtf(&rtf)
    } else if ext == "docx" {
        extract_ooxml_or_odf_text(bytes, true)?
    } else if ext == "odt" {
        extract_ooxml_or_odf_text(bytes, false)?
    } else if ext == "pdf" {
        extract_pdf_text(bytes)?
    } else {
        return Err("Reading legacy .doc files requires macOS; on other platforms choose PDF, Word (.docx), ODT, text, Markdown, CSV, JSON, YAML, XML, HTML, or RTF.".into());
    };
    if raw_text.is_empty() {
        return Err("That file had no readable text.".into());
    }
    Ok(raw_text)
}

/// Documents the helper reads, by extension.
pub fn readable(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "csv"
            | "tsv"
            | "json"
            | "log"
            | "xml"
            | "yaml"
            | "yml"
            | "pdf"
            | "docx"
            | "doc"
            | "rtf"
            | "rtfd"
            | "odt"
            | "html"
            | "htm"
            | "webarchive"
    )
}

/// Decodes the `x-name` header (the interface sends it percent-encoded).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = s
                .get(i + 1..i + 3)
                .filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()));
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A safe file name for the temporary copy: letters, digits, dot, dash, underscore.
pub fn safe_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned.chars().take(120).collect()
    }
}

fn helper(app: &AppHandle) -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err("This needs macOS.".into());
    }
    helper_path(app).ok_or_else(|| {
        "Reading context is not included in this build (development build). Release builds ship it inside the app.".to_string()
    })
}

async fn run(app: &AppHandle, args: Vec<String>) -> Result<ContextText, String> {
    let h = helper(app)?;
    let out = tauri::async_runtime::spawn_blocking(move || run_helper(h, args))
        .await
        .map_err(|e| e.to_string())??;
    parse_context(&out)
}

/// The text selected in the app the user was working in.
#[tauri::command]
pub async fn context_selection(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ContextText, String> {
    allowed(&state, Capability::Applications, "Applications")?;
    let out = run(
        &app,
        vec!["selection".into(), std::process::id().to_string()],
    )
    .await;
    if let Ok(c) = &out {
        crate::cognition::pulse_later(&app, "Perception", format!("Read {}", c.label), true);
    }
    out
}

/// One photo from the camera when the user asks; its text read on the Mac.
#[tauri::command]
pub async fn context_camera(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ContextText, String> {
    allowed(&state, Capability::Camera, "Camera")?;
    let out = run(&app, vec!["camera".into()]).await;
    if out.is_ok() {
        crate::cognition::pulse_later(
            &app,
            "Perception",
            "Looked through the camera".into(),
            false,
        );
    }
    out
}

/// A document the user picked (raw body; header `x-name`). The copy is deleted after reading.
#[tauri::command]
pub async fn context_file(
    app: AppHandle,
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<ContextText, String> {
    allowed(&state, Capability::FilesAndFolders, "Files & Folders")?;
    let name = safe_name(&percent_decode(
        request
            .headers()
            .get("x-name")
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    ));
    if !readable(&name) {
        return Err("Choose a text, Markdown, PDF, Word, RTF or web page file.".into());
    }
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD {
        return Err("The file must be smaller than 60 MB.".into());
    }
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("context");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{seq}-{name}"));
    crate::hardening::write_private_file(&path, bytes)?;
    let result = if cfg!(target_os = "macos") && helper_path(&app).is_some() {
        run(
            &app,
            vec!["read".into(), path.to_string_lossy().into_owned()],
        )
        .await
    } else {
        extract_document_text(&name, bytes)
    };
    let _ = std::fs::remove_file(&path);
    result
}

/// Files found by the last Search; only these can be opened by path.
#[derive(Default)]
pub struct Found(pub(crate) Mutex<Vec<PathBuf>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundFile {
    pub path: String,
    pub name: String,
    pub folder: String,
}

fn clean_search_terms(words: &str) -> Option<Vec<String>> {
    let cleaned: String = words
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_' | '.'))
        .collect();
    let terms: Vec<String> = cleaned
        .split_whitespace()
        .take(6)
        .map(str::to_string)
        .collect();
    (!terms.is_empty()).then_some(terms)
}

/// Spotlight query for document names or contents in the user's home folder.
pub fn spotlight_query(words: &str) -> Option<String> {
    let terms = clean_search_terms(words)?;
    let all = terms
        .iter()
        .map(|t| format!("(kMDItemDisplayName == \"*{t}*\"cd || kMDItemTextContent == \"{t}*\"cd)"))
        .collect::<Vec<_>>()
        .join(" && ");
    Some(all)
}

const SKIP_SEARCH_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "AppData",
    "Library",
    "Application Data",
    "Local Settings",
    "dist",
    "build",
    "venv",
    "__pycache__",
];

fn format_found_files(paths: &[PathBuf], home: &Path) -> Vec<FoundFile> {
    let home_str = home.to_string_lossy();
    paths
        .iter()
        .map(|p| FoundFile {
            path: p.to_string_lossy().into_owned(),
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: p
                .parent()
                .map(|d| d.to_string_lossy().replacen(home_str.as_ref(), "~", 1))
                .unwrap_or_default(),
        })
        .collect()
}

/// Bounded cross-platform search over readable documents in `home`
/// (matches filenames first, then small text/Markdown/HTML/RTF contents).
pub fn search_home_files(home: &Path, words: &str) -> Option<Vec<PathBuf>> {
    let terms = clean_search_terms(words)?;
    let lower_terms: Vec<String> = terms.iter().map(|t| t.to_ascii_lowercase()).collect();

    let mut name_hits: Vec<PathBuf> = Vec::new();
    let mut text_hits: Vec<PathBuf> = Vec::new();
    let mut queue = VecDeque::from([(home.to_path_buf(), 0usize)]);
    let mut visited_dirs = 0usize;
    let mut checked_files = 0usize;
    const MAX_DEPTH: usize = 5;
    const MAX_DIRS: usize = 2_500;
    const MAX_FILES: usize = 12_000;
    const MAX_SCAN_BYTES: u64 = 512 * 1024;

    while let Some((dir, depth)) = queue.pop_front() {
        if visited_dirs >= MAX_DIRS || checked_files >= MAX_FILES || name_hits.len() >= MAX_RESULTS
        {
            break;
        }
        visited_dirs += 1;
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if checked_files >= MAX_FILES {
                break;
            }
            let path = entry.path();
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if depth < MAX_DEPTH
                    && !SKIP_SEARCH_DIRS
                        .iter()
                        .any(|skip| skip.eq_ignore_ascii_case(&name))
                {
                    queue.push_back((path, depth + 1));
                }
                continue;
            }
            if !ft.is_file() || !readable(&name) {
                continue;
            }
            checked_files += 1;
            let name_lower = name.to_ascii_lowercase();
            if lower_terms.iter().all(|t| name_lower.contains(t)) {
                name_hits.push(path);
                continue;
            }
            if text_hits.len() < MAX_RESULTS {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let scannable =
                    is_plain_text_ext(&ext) || matches!(ext.as_str(), "html" | "htm" | "rtf");
                if scannable
                    && entry
                        .metadata()
                        .map(|m| m.len() <= MAX_SCAN_BYTES)
                        .unwrap_or(false)
                {
                    if let Ok(raw) = std::fs::read(&path) {
                        let hay = format!(
                            "{name_lower}\n{}",
                            String::from_utf8_lossy(&raw).to_ascii_lowercase()
                        );
                        if lower_terms.iter().all(|t| hay.contains(t)) {
                            text_hits.push(path);
                        }
                    }
                }
            }
        }
    }
    name_hits.extend(text_hits);
    name_hits.truncate(MAX_RESULTS);
    Some(name_hits)
}

pub(crate) fn encode_uri_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for &b in raw.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{b:02X}");
            }
        }
    }
    out
}

pub(crate) fn search_computer_paths(home: &Path, query: &str) -> Result<Vec<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let q = spotlight_query(query).ok_or("Type a word to search for.")?;
        let home_str = home.to_string_lossy().into_owned();
        if let Ok(out) = Command::new("/usr/bin/mdfind")
            .args(["-onlyin", &home_str, &q])
            .output()
        {
            let hits: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(PathBuf::from)
                .filter(|p| {
                    p.is_file()
                        && readable(&p.to_string_lossy())
                        && !p
                            .components()
                            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                })
                .take(MAX_RESULTS)
                .collect();
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
    }
    if clean_search_terms(query).is_none() {
        return Err("Type a word to search for.".into());
    }
    search_home_files(home, query).ok_or_else(|| "Type a word to search for.".into())
}

pub(crate) fn format_found_files_list(paths: &[PathBuf], home: &Path) -> Vec<FoundFile> {
    format_found_files(paths, home)
}

/// Searches the user's files by name and content (Spotlight on macOS,
/// bounded home-folder document walk on Windows and Linux).
#[tauri::command]
pub async fn context_search(
    state: State<'_, AppState>,
    found: State<'_, Found>,
    query: String,
) -> Result<Vec<FoundFile>, String> {
    allowed(&state, Capability::FilesAndFolders, "Files & Folders")?;
    let home = crate::computer::home_dir()?;
    let home_clone = home.clone();
    let paths: Vec<PathBuf> =
        tauri::async_runtime::spawn_blocking(move || search_computer_paths(&home_clone, &query))
            .await
            .map_err(|e| e.to_string())??;
    let files = format_found_files(&paths, &home);
    *found.0.lock().map_err(|e| e.to_string())? = paths;
    Ok(files)
}

/// Reads one file from the last Search's results.
#[tauri::command]
pub async fn context_open_found(
    app: AppHandle,
    state: State<'_, AppState>,
    found: State<'_, Found>,
    path: String,
) -> Result<ContextText, String> {
    allowed(&state, Capability::FilesAndFolders, "Files & Folders")?;
    let p = PathBuf::from(&path);
    if !found.0.lock().map_err(|e| e.to_string())?.contains(&p) {
        return Err("Open files from the search results.".into());
    }
    if cfg!(target_os = "macos") && helper_path(&app).is_some() {
        return run(&app, vec!["read".into(), path]).await;
    }
    let meta = std::fs::metadata(&p).map_err(|e| format!("Could not read that file: {e}"))?;
    if meta.len() > MAX_UPLOAD as u64 {
        return Err("The file must be smaller than 60 MB.".into());
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let bytes = std::fs::read(&p).map_err(|e| format!("Could not read that file: {e}"))?;
    extract_document_text(&name, &bytes)
}

/// Largest page read, and how long to wait for it.
const MAX_PAGE: usize = 4 * 1024 * 1024;
const MAX_TEXT: usize = 12_000;

/// True only for globally routable public IP addresses (blocks loopback, private LAN,
/// CGNAT, link-local metadata, documentation, benchmark, multicast, and IPv4-mapped local ranges).
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let cgnat = a == 100 && (b & 0xc0) == 64;
            let bench = a == 198 && (b == 18 || b == 19);
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_unspecified()
                && !v4.is_broadcast()
                && !v4.is_multicast()
                && !v4.is_documentation()
                && !cgnat
                && !bench
                && a != 0
                && a < 240
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(mapped));
            }
            let seg = v6.segments();
            let unique_local = (seg[0] & 0xfe00) == 0xfc00;
            let link_local = (seg[0] & 0xffc0) == 0xfe80;
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && !unique_local
                && !link_local
        }
    }
}

pub(crate) fn is_public_host(host: &str) -> bool {
    let bare = host.trim_matches(['[', ']']);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    let dom = bare.trim_end_matches('.').to_ascii_lowercase();
    if dom.is_empty() || !dom.contains('.') || dom.starts_with('.') || dom.contains("..") {
        return false;
    }
    dom != "localhost"
        && ![
            ".localhost",
            ".local",
            ".internal",
            ".localdomain",
            ".lan",
            ".home",
            ".arpa",
        ]
        .iter()
        .any(|sfx| dom.ends_with(sfx))
}

pub(crate) fn resolve_public_host(url: &reqwest::Url) -> Result<(), String> {
    let Some(host) = url.host_str() else {
        return Err("Missing web host.".into());
    };
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(addrs) = (host, port).to_socket_addrs() {
        for addr in addrs {
            if !is_public_ip(addr.ip()) {
                return Err(
                    "Private, loopback, or internal network addresses cannot be read.".into(),
                );
            }
        }
    }
    Ok(())
}

/// Only public web pages: http(s) with a valid non-internal host and no embedded credentials.
pub fn web_url(input: &str) -> Result<String, String> {
    let s = input.trim();
    if s.is_empty() || s.len() > 2048 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Paste a web address such as https://example.com/page.".into());
    }
    let with_scheme = if s.starts_with("http://") || s.starts_with("https://") {
        s.to_string()
    } else {
        format!("https://{s}")
    };
    let url = reqwest::Url::parse(&with_scheme)
        .map_err(|_| "Paste a web address such as https://example.com/page.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https web addresses can be read.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Web addresses cannot contain embedded credentials.".into());
    }
    let Some(host) = url.host_str() else {
        return Err("Paste a web address such as https://example.com/page.".into());
    };
    if !is_public_host(host) {
        return Err("Private, loopback, or internal network addresses cannot be read.".into());
    }
    Ok(url.to_string())
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            "rsquo" | "lsquo" => Some('\''),
            "rdquo" | "ldquo" => Some('"'),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16)
                .ok()
                .and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Removes every `<tag …>…</tag>` block (case-insensitive) for the given tags,
/// in one pass over the page.
fn drop_blocks(html: &str, tags: &[&str]) -> String {
    // ASCII lowercasing keeps every byte position.
    let lower = html.to_ascii_lowercase();
    // `<nav` must not match `<navigation`.
    let opens_with = |at: usize, tag: &str| {
        lower[at + 1..].starts_with(tag)
            && !lower.as_bytes()[at + 1 + tag.len()..]
                .first()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-')
    };
    let mut out = String::with_capacity(html.len());
    let mut from = 0;
    let mut look = 0;
    while let Some(at) = lower[look..].find('<').map(|p| look + p) {
        let Some(tag) = tags.iter().find(|t| opens_with(at, t)) else {
            look = at + 1;
            continue;
        };
        out.push_str(&html[from..at]);
        out.push(' ');
        let close = format!("</{tag}>");
        from = lower[at..]
            .find(&close)
            .map_or(html.len(), |e| at + e + close.len());
        look = from;
    }
    out.push_str(&html[from..]);
    out
}

/// The readable text of a page: its title and the main content (article or
/// main when the page has one), without scripts, styles, menus or footers.
pub fn page_text(html: &str) -> (String, String) {
    let lower = html.to_ascii_lowercase();
    let title = lower
        .find("<title")
        .and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
        .and_then(|s| {
            lower[s..]
                .find("</title>")
                .map(|e| decode_entities(html[s..s + e].trim()))
        })
        .unwrap_or_default();
    let body = drop_blocks(
        html,
        &["script", "style", "noscript", "svg", "template", "iframe"],
    );
    let lower = body.to_ascii_lowercase();
    let pick = |tag: &str| -> Option<String> {
        let start = lower.find(&format!("<{tag}"))?;
        let end = lower.rfind(&format!("</{tag}>"))?;
        (end > start).then(|| body[start..end].to_string())
    };
    let main = pick("article")
        .or_else(|| pick("main"))
        .unwrap_or_else(|| drop_blocks(&body, &["nav", "header", "footer", "aside", "form"]));
    // Block-level tags become line breaks; every other tag is removed.
    let mut text = String::with_capacity(main.len() / 2);
    let mut in_tag = false;
    let mut tag = String::new();
    for c in main.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "p" | "br"
                        | "div"
                        | "li"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "tr"
                        | "section"
                        | "blockquote"
                        | "pre"
                ) {
                    text.push('\n');
                } else if matches!(name.as_str(), "td" | "th" | "img" | "hr") {
                    text.push(' ');
                }
            }
            _ if in_tag => tag.push(c),
            _ => text.push(c),
        }
    }
    let text = decode_entities(&text);
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    (title, lines.join("\n"))
}

/// Reads one web page the user pasted.
#[tauri::command]
pub async fn context_website(
    state: State<'_, AppState>,
    url: String,
) -> Result<ContextText, String> {
    allowed(&state, Capability::WebsiteContext, "Website context")?;
    fetch_website_text(&url).await
}

/// Synchronously fetches and extracts clean readable text from a public `http(s)` URL with SSRF protection.
pub(crate) fn fetch_website_text_sync(raw_url: &str) -> Result<ContextText, String> {
    fetch_whole_website_sync(raw_url).map(clipped)
}

/// Cuts the text to what fits in one question to the brain.
fn clipped(mut ctx: ContextText) -> ContextText {
    let (text, cut) = clip_text(&ctx.text, MAX_TEXT);
    ctx.truncated |= cut;
    ctx.text = text;
    ctx
}

/// The whole readable text of a page (long pages are not cut).
pub(crate) fn fetch_whole_website_sync(raw_url: &str) -> Result<ContextText, String> {
    let url = web_url(raw_url)?;
    let html = fetch_public_text(&url, &["html", "text"])?;
    let (title, text) = page_text(&html);
    if text.trim().is_empty() {
        return Err(
            "No readable text was found on that page (it may need a browser to load).".into(),
        );
    }
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    let label = if title.is_empty() {
        format!("Website · {host}")
    } else {
        format!("Website · {host} — {title}")
    };
    Ok(ContextText {
        label,
        text: format!("{url}\n\n{text}"),
        truncated: false,
        preview: None,
    })
}

/// Downloads a text from a public address (never a private one, also not after a redirect).
/// `kinds`: what the content type may contain.
pub(crate) fn fetch_public_text(raw_url: &str, kinds: &[&str]) -> Result<String, String> {
    let url = web_url(raw_url)?;
    let parsed = reqwest::Url::parse(&url).map_err(|e| e.to_string())?;
    resolve_public_host(&parsed)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("Too many redirects.");
            }
            let ok = web_url(attempt.url().as_str())
                .and_then(|u| reqwest::Url::parse(&u).map_err(|e| e.to_string()))
                .and_then(|u| resolve_public_host(&u))
                .is_ok();
            if ok {
                attempt.follow()
            } else {
                attempt.error("Blocked redirect to a private or invalid address.")
            }
        }))
        .user_agent("Mozilla/5.0 (Macintosh; Apple Silicon) NexonicAI/0.1 (reads one page the user asked for)")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("The page could not be reached: {e}"))?;
    if web_url(resp.url().as_str()).is_err() {
        return Err("Blocked redirect to a private or invalid address.".into());
    }
    if !resp.status().is_success() {
        return Err(format!("The page answered {}.", resp.status()));
    }
    let kind = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !kind.is_empty() && !kinds.iter().any(|k| kind.contains(k)) {
        return Err("That link is not a web page (it may be a file to download).".into());
    }
    let mut bytes = Vec::new();
    resp.take((MAX_PAGE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PAGE {
        return Err("The page is too large to read.".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Fetches and extracts clean readable text from a public `http(s)` URL with SSRF protection.
pub(crate) async fn fetch_website_text(raw_url: &str) -> Result<ContextText, String> {
    let raw = raw_url.to_string();
    tauri::async_runtime::spawn_blocking(move || fetch_website_text_sync(&raw))
        .await
        .map_err(|e| e.to_string())?
}

/// Fetches a public website and prioritizes lines matching `question`.
pub(crate) fn web_find_sync(raw_url: &str, question: &str) -> Result<ContextText, String> {
    Ok(focus_on_question(
        fetch_whole_website_sync(raw_url)?,
        question,
    ))
}

/// Puts the lines that best match `question` first (used by `web_find` and `browse_web`),
/// wherever they are on the page, then cuts the text to size.
pub(crate) fn focus_on_question(mut ctx: ContextText, question: &str) -> ContextText {
    let q_terms: Vec<String> = question
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(str::to_string)
        .collect();
    if q_terms.is_empty() {
        return clipped(ctx);
    }
    let mut scored: Vec<(usize, usize, &str)> = ctx
        .text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(idx, line)| {
            let lower = line.to_ascii_lowercase();
            let hits = q_terms
                .iter()
                .filter(|t| lower.contains(t.as_str()))
                .count();
            (hits, idx, line)
        })
        .filter(|(hits, _, _)| *hits > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let top_matches: Vec<&str> = scored.into_iter().take(18).map(|(_, _, l)| l).collect();
    if !top_matches.is_empty() {
        let excerpt = top_matches.join("\n");
        ctx.text = format!(
            "Most relevant matches for \"{}\":\n{}\n\nFull page extract:\n{}",
            question.trim(),
            excerpt,
            ctx.text
        );
    }
    clipped(ctx)
}

/// Largest index `<= i` that is a char boundary of `s` (stable stand-in for
/// `str::floor_char_boundary`, keeping the 1.80 MSRV).
pub(crate) fn floor_char_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn strip_inline_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The results on a DuckDuckGo page: title, address and description, without the adverts.
fn search_hits(html: &str) -> Vec<String> {
    const MARK: &str = "class=\"result__a\"";
    let starts: Vec<usize> = html.match_indices(MARK).map(|(p, _)| p).collect();
    let mut hits = Vec::new();
    for (i, &pos) in starts.iter().enumerate() {
        // Byte offsets must land on UTF-8 boundaries (non-English results would panic).
        let win_start = floor_char_boundary(html, pos.saturating_sub(220));
        let a_start = html[win_start..pos]
            .rfind("<a ")
            .map(|rel| win_start + rel)
            .unwrap_or(pos);
        // Up to the next result, so that a long address does not cost the description.
        let next = starts.get(i + 1).copied().unwrap_or(html.len());
        let a_end = floor_char_boundary(html, next.min(pos + 6_000));
        let tag_head = html[a_start..a_end].split('>').next().unwrap_or("");
        let link = tag_head
            .split("href=\"")
            .nth(1)
            .and_then(|h| h.split('"').next())
            .unwrap_or("");
        let mut clean_link = decode_entities(link);
        if let Some(uddg_pos) = clean_link.find("uddg=") {
            let encoded = clean_link[uddg_pos + 5..].split('&').next().unwrap_or("");
            clean_link = percent_decode(encoded);
        }
        let advert = clean_link.contains("duckduckgo.com/y.js");
        let after_cls = &html[pos..a_end];
        let title = strip_inline_html(
            after_cls
                .split_once('>')
                .and_then(|(_, rest)| rest.split_once("</a>"))
                .map(|(t, _)| t)
                .unwrap_or(""),
        );
        let snippet = strip_inline_html(
            after_cls
                .split("result__snippet")
                .nth(1)
                .and_then(|r| r.split_once('>'))
                .map(|(_, r)| {
                    let end = r.find("</a>").or_else(|| r.find("</div>"));
                    &r[..end.unwrap_or(r.len())]
                })
                .unwrap_or(""),
        );
        if advert || title.is_empty() || !clean_link.starts_with("http") {
            continue;
        }
        let n = hits.len() + 1;
        hits.push(if snippet.is_empty() {
            format!("{n}. {title}\n   {clean_link}")
        } else {
            format!("{n}. {title}\n   {clean_link}\n   {snippet}")
        });
        if n == 8 {
            break;
        }
    }
    hits
}

/// Searches the public web cleanly via DuckDuckGo HTML endpoint (SSRF-guarded).
pub(crate) fn web_search_sync(raw_query: &str) -> Result<ContextText, String> {
    let clean = raw_query.trim();
    if clean.is_empty() {
        return Err("Enter a web search query.".into());
    }
    let url = format!(
        "https://html.duckduckgo.com/html/?q={}",
        encode_uri_component(clean)
    );
    let parsed = reqwest::Url::parse(&url).map_err(|e| e.to_string())?;
    resolve_public_host(&parsed)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(18))
        // Only follow redirects that stay on DuckDuckGo (no SSRF via redirect).
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let on_ddg = attempt
                .url()
                .host_str()
                .is_some_and(|h| h == "duckduckgo.com" || h.ends_with(".duckduckgo.com"));
            if attempt.previous().len() < 3 && attempt.url().scheme() == "https" && on_ddg {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .user_agent("Mozilla/5.0 (NexonicAI) Desktop/0.3")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("Web search failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Web search returned {}.", resp.status()));
    }
    let mut bytes = Vec::new();
    resp.take(1_500_000)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let html = String::from_utf8_lossy(&bytes);

    let hits = search_hits(&html);
    if hits.is_empty() {
        // Said as an error, so nobody takes "the search was refused" for "there is nothing about this".
        if !html.contains("no-results") {
            return Err(
                "The search site did not answer with results this time (it may be asking whether a person is searching). Try again in a minute, or open the search in the browser."
                    .into(),
            );
        }
        return Ok(ContextText {
            label: format!("Web Search · {clean}"),
            text: format!("Nothing was found for \"{clean}\"."),
            truncated: false,
            preview: None,
        });
    }
    Ok(ContextText {
        label: format!("Web Search · {clean}"),
        text: hits.join("\n\n"),
        truncated: false,
        preview: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_results_keep_their_descriptions_and_drop_adverts() {
        let long = "x".repeat(1_200);
        let page = format!(
            r#"<div class="result result--ad"><a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad_domain=shop.example&amp;u3={long}">Buy now</a><a class="result__snippet" href="z">Advert</a></div>
<div class="result"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.example%2Fdocs&amp;rut={long}">The <b>docs</b> &amp; more</a><a class="result__snippet" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.example&amp;rut={long}">How the <b>thing</b> works, موسم</a></div>
<div class="result"><a rel="nofollow" class="result__a" href="https://b.example/">B</a></div>"#
        );
        assert_eq!(
            search_hits(&page),
            [
                "1. The docs & more\n   https://a.example/docs\n   How the thing works, موسم",
                "2. B\n   https://b.example/"
            ]
        );
        assert!(search_hits("<p>Please confirm you are a person</p>").is_empty());
    }

    #[test]
    fn camera_answers_carry_only_jpeg_previews() {
        let c = parse_context(r#"{"type":"camera","text":"Invoice 42","lines":1,"truncated":false,"preview":"data:image/jpeg;base64,AA"}"#).unwrap();
        assert_eq!(c.label, "Camera · photo");
        assert!(c.preview.is_some());
        assert!(parse_context(
            r#"{"type":"camera","text":"","lines":0,"truncated":false,"preview":"http://x"}"#
        )
        .is_err());
    }

    #[test]
    fn helper_answers_become_context() {
        let s = parse_context(r#"{"type":"selection","app":"Safari","title":"Docs","text":"Hello","truncated":false}"#).unwrap();
        assert_eq!(s.label, "Selection · Safari — Docs");
        let f = parse_context(
            r#"{"type":"file","name":"plan.pdf","text":"Goals","truncated":true,"pages":3}"#,
        )
        .unwrap();
        assert_eq!(f.label, "File · plan.pdf · 3 pages");
        assert!(f.truncated);
        assert_eq!(
            parse_context(
                r#"{"type":"error","message":"Nothing is selected","code":"noSelection"}"#
            )
            .unwrap_err(),
            "Nothing is selected"
        );
        assert!(parse_context("").is_err());
    }

    #[test]
    fn only_documents_with_safe_names() {
        assert!(readable("Plan.PDF"));
        assert!(readable("notes.md"));
        assert!(!readable("app.dmg"));
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("my plan (v2).docx"), "my_plan__v2_.docx");
        assert_eq!(percent_decode("my%20plan%E2%80%94v2.pdf"), "my plan—v2.pdf");
        assert_eq!(percent_decode("50%"), "50%");
        assert_eq!(
            safe_name(&percent_decode("Meeting%20notes.md")),
            "Meeting_notes.md"
        );
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name(""), "file");
    }

    #[test]
    fn web_addresses_only() {
        assert_eq!(web_url("example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(
            web_url(" http://news.site/x?y=1 ").unwrap(),
            "http://news.site/x?y=1"
        );
        assert!(web_url("file:///etc/passwd").is_err());
        assert!(web_url("localhost").is_err());
        assert!(web_url("https://user@host.com").is_err());
        assert!(web_url("two words.com").is_err());
        // M43 SSRF blocks: loopback, RFC1918 LAN, link-local metadata, integer IP, IPv6 mapped, .internal/.local
        assert!(web_url("http://127.0.0.1:8080/").is_err());
        assert!(web_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(web_url("http://192.168.1.1/").is_err());
        assert!(web_url("http://10.0.0.1/").is_err());
        assert!(web_url("http://100.64.0.1/").is_err());
        assert!(web_url("http://2130706433/").is_err());
        assert!(web_url("http://[::1]:1420/").is_err());
        assert!(web_url("http://[::ffff:127.0.0.1]/").is_err());
        assert!(web_url("http://printer.local/").is_err());
        assert!(web_url("http://metadata.google.internal/").is_err());
    }

    #[test]
    fn pages_become_readable_text() {
        let html = r#"<html><head><title>Plan &amp; Goals</title><style>p{}</style><script>alert(1)</script></head>
            <body><nav>Home | About</nav><article><h1>Our plan</h1><p>Launch in <b>December</b>.</p>
            <p>Hire a designer&nbsp;&#8212; part-time.</p></article><footer>© 2026</footer></body></html>"#;
        let (title, text) = page_text(html);
        assert_eq!(title, "Plan & Goals");
        assert_eq!(
            text,
            "Our plan\nLaunch in December.\nHire a designer — part-time."
        );
        let (_, plain) =
            page_text("<body><nav>Menu</nav><div>Only text</div><footer>x</footer></body>");
        assert_eq!(plain, "Only text");
    }

    #[test]
    fn spotlight_queries_are_cleaned() {
        assert_eq!(
            spotlight_query("budget 2026").unwrap(),
            "(kMDItemDisplayName == \"*budget*\"cd || kMDItemTextContent == \"budget*\"cd) && (kMDItemDisplayName == \"*2026*\"cd || kMDItemTextContent == \"2026*\"cd)"
        );
        // Quotes and operators cannot break out of the query.
        assert_eq!(
            spotlight_query("a\" || x == \"").unwrap(),
            "(kMDItemDisplayName == \"*a*\"cd || kMDItemTextContent == \"a*\"cd) && (kMDItemDisplayName == \"*x*\"cd || kMDItemTextContent == \"x*\"cd)"
        );
        assert!(spotlight_query("  \"  ").is_none());
    }

    #[test]
    fn rtf_keeps_urdu_and_never_panics_on_odd_input() {
        // "سلام" the way Word writes it, each letter with a "?" for old readers.
        let urdu = r"{\rtf1\ansi\uc1 \u1587?\u1604?\u1575?\u1605? Ali\par}";
        assert_eq!(strip_rtf(urdu), "سلام Ali");
        // Two stand-ins, smart quotes, an emoji as a surrogate pair.
        assert_eq!(
            strip_rtf(r"{\rtf1{\uc2\u8212\'97\'97}x \'93hi\'94 \u-10179?\u-8704?}"),
            "—x “hi” 😀"
        );
        assert_eq!(strip_rtf(r"a\'é b\'9"), "aé b9");
        assert_eq!(strip_rtf(r"cut \u"), "cut");
        let _ = strip_rtf(r"}}}\'");
        let _ = strip_rtf("\\é{\\*\\x}");
    }

    #[test]
    fn an_answer_far_down_a_long_page_is_found() {
        let mut text = "filler line about nothing\n".repeat(2_000);
        text.push_str("The warranty lasts 24 months.");
        let ctx = ContextText {
            label: "Website".into(),
            text,
            truncated: false,
            preview: None,
        };
        let out = focus_on_question(ctx, "how long is the warranty");
        assert!(out.text.contains("The warranty lasts 24 months."));
        assert!(out.truncated && out.text.chars().count() <= MAX_TEXT);
    }

    #[test]
    fn percent_signs_before_other_letters_are_kept() {
        assert_eq!(percent_decode("100%é"), "100%é");
        assert_eq!(percent_decode("a%+1b%zz"), "a%+1b%zz");
    }

    #[test]
    fn hidden_blocks_are_removed_quickly_and_by_whole_tag() {
        assert_eq!(
            drop_blocks(
                "a<NAV class=x>menu</nav>b<navigation>c</navigation>",
                &["nav"]
            ),
            "a b<navigation>c</navigation>"
        );
        assert_eq!(drop_blocks("x<script>never closed", &["script"]), "x ");
        let page = "<svg></svg>word ".repeat(60_000);
        let started = std::time::Instant::now();
        assert!(drop_blocks(&page, &["svg"]).starts_with(" word"));
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn cross_platform_document_extraction_handles_text_html_and_rtf() {
        let md = extract_document_text("notes.md", b"# Heading\r\nHello world").unwrap();
        assert_eq!(md.label, "File · notes.md");
        assert_eq!(md.text, "# Heading\nHello world");
        assert!(!md.truncated);

        let html = extract_document_text(
            "brief.html",
            b"<html><head><title>Brief</title></head><body><p>Ready for launch.</p></body></html>",
        )
        .unwrap();
        assert_eq!(html.text, "Brief\n\nReady for launch.");

        let rtf = extract_document_text(
            "memo.rtf",
            br"{\rtf1\ansi{\fonttbl\f0 Helvetica;}\par Team meeting at 10am.\par Bring Q4 roadmap.}",
        )
        .unwrap();
        assert_eq!(rtf.text, "Team meeting at 10am.\nBring Q4 roadmap.");

        let doc_err = extract_document_text("legacy.doc", b"\xD0\xCF\x11\xE0").unwrap_err();
        assert!(doc_err.contains("macOS"));
    }

    #[test]
    fn cross_platform_search_finds_names_and_contents_and_skips_ignored_dirs() {
        let root = std::env::temp_dir().join(format!("nx-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("notes")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();

        std::fs::write(root.join("notes/q4_budget.md"), "# Budget\nReview totals").unwrap();
        std::fs::write(
            root.join("notes/roadmap.txt"),
            "Milestones: December budget review",
        )
        .unwrap();
        std::fs::write(root.join(".hidden/secret_budget.md"), "hidden").unwrap();
        std::fs::write(root.join("node_modules/pkg/budget.md"), "dep").unwrap();

        let hits = search_home_files(&root, "budget").unwrap();
        assert_eq!(hits.len(), 2);
        // Filename matches rank before content-only matches, and hidden/node_modules are skipped.
        assert_eq!(hits[0].file_name().unwrap(), "q4_budget.md");
        assert_eq!(hits[1].file_name().unwrap(), "roadmap.txt");

        let formatted = format_found_files(&hits, &root);
        assert_eq!(
            formatted[0].folder,
            format!("~{}notes", std::path::MAIN_SEPARATOR)
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    fn make_single_file_zip(name: &str, content: &[u8], deflate: bool) -> Vec<u8> {
        use std::io::Write;
        let (method, compressed): (u16, Vec<u8>) = if deflate {
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(content).unwrap();
            (8, enc.finish().unwrap())
        } else {
            (0, content.to_vec())
        };
        let mut out = Vec::new();
        let local_offset = out.len() as u32;
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&compressed);

        let cd_offset = out.len() as u32;
        out.extend_from_slice(&0x02014b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&local_offset.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let cd_size = (out.len() as u32) - cd_offset;

        out.extend_from_slice(&0x06054b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn cross_platform_extracts_compressed_docx_and_stored_odt() {
        let docx_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Project Brief</w:t></w:r></w:p>
    <w:p><w:r><w:t>Budget:</w:t></w:r><w:r><w:tab/><w:t>$4200</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_single_file_zip("word/document.xml", docx_xml, true);
        let parsed_docx = extract_document_text("brief.docx", &docx).unwrap();
        assert_eq!(parsed_docx.label, "File · brief.docx");
        assert_eq!(parsed_docx.text, "Project Brief\nBudget:\t$4200");

        let odt_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body><office:text>
    <text:h>Release Notes</text:h>
    <text:p>Cross-platform <text:span>Nexo</text:span> build<office:annotation><text:p>ignore me</text:p></office:annotation></text:p>
  </office:text></office:body>
</office:document-content>"#;
        let odt = make_single_file_zip("content.xml", odt_xml, false);
        let parsed_odt = extract_document_text("notes.odt", &odt).unwrap();
        assert_eq!(parsed_odt.text, "Release Notes\nCross-platform Nexo build");
    }

    #[test]
    fn cross_platform_extracts_uncompressed_and_flate_pdf_and_ignores_images() {
        use std::io::Write;
        let plain_stream = b"BT /F1 12 Tf 72 720 Td (Hello \\(Nexo\\) World) Tj ET";
        let flate_src = b"BT /F1 12 Tf 72 700 Td [(Cross) -200 (Platform) 0 ( PDF)] TJ T* <FEFF00550054004600310036> Tj ET";
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(flate_src).unwrap();
        let compressed = enc.finish().unwrap();

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.7\n1 0 obj << /Length 50 >>\nstream\n");
        pdf.extend_from_slice(plain_stream);
        pdf.extend_from_slice(b"\nendstream\nendobj\n2 0 obj << /Filter /FlateDecode >>\nstream\n");
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n3 0 obj << /Subtype /Image /Filter /DCTDecode >>\nstream\nBT (Should be ignored) Tj ET\nendstream\nendobj\n%%EOF");

        let parsed = extract_document_text("brief.pdf", &pdf).unwrap();
        assert!(parsed.text.contains("Hello (Nexo) World"));
        assert!(parsed.text.contains("Cross Platform PDF"));
        assert!(parsed.text.contains("UTF16"));
        assert!(!parsed.text.contains("Should be ignored"));
        assert!(extract_document_text("broken.pdf", b"not a pdf").is_err());
    }
}
