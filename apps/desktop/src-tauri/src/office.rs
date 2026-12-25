//! Word and Excel files from plain text (M119): `TOOL: file write_file | ~/Documents/offer.docx | …`
//! takes the text as Nexo writes it, with Markdown headings, lists and tables; `.xlsx` takes a
//! Markdown table or comma-separated lines. No other program is needed.

use std::io::Write;

/// The bytes of a file with this ending, or `None` when the text is written as it is.
pub fn from_text(ext: &str, text: &str) -> Option<Result<Vec<u8>, String>> {
    match ext {
        "docx" => Some(docx(text)),
        "xlsx" => Some(xlsx(text)),
        "doc" | "dot" | "dotx" | "xls" | "xlsm" | "ppt" | "pptx" | "pdf" | "odt" | "ods" | "odp"
        | "pages" | "numbers" | "key" | "rtf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic"
        | "zip" | "mp3" | "mp4" | "mov" => Some(Err(format!(
            "Nexo cannot make .{ext} files. It can make Word (.docx), Excel (.xlsx), web pages (.html) and text files."
        ))),
        _ => None,
    }
}

// ---------- the zip around it ----------

/// A zip archive of these files.
fn zip(files: &[(&str, String)]) -> Result<Vec<u8>, String> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let mut crc = flate2::Crc::new();
        crc.update(text.as_bytes());
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let size = |n: usize| u32::try_from(n).map_err(|_| "This is too much for one file.");
        let at = size(out.len())?;
        // What the entry in front of the data and the one in the list at the end have in common.
        let mut head = Vec::new();
        head.extend(20u16.to_le_bytes()); // version needed
        head.extend(0x0800u16.to_le_bytes()); // names are UTF-8
        head.extend(8u16.to_le_bytes()); // deflate
        head.extend(0u16.to_le_bytes()); // time
        head.extend(0x5A21u16.to_le_bytes()); // a fixed date: 1 January 2025
        head.extend(crc.sum().to_le_bytes());
        head.extend(size(packed.len())?.to_le_bytes());
        head.extend(size(text.len())?.to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend(0u16.to_le_bytes()); // no extra field
        out.extend(0x0403_4B50u32.to_le_bytes());
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(packed);
        index.extend(0x0201_4B50u32.to_le_bytes());
        index.extend(20u16.to_le_bytes()); // made by
        index.extend(&head);
        index.extend([0u8; 10]); // no comment, first disk, no attributes
        index.extend(at.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let (at, len, n) = (out.len() as u32, index.len() as u32, files.len() as u16);
    out.extend(index);
    out.extend(0x0605_4B50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend(len.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push(' '),
            // Not allowed in XML at all.
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

fn rels(list: &[(&str, &str)]) -> String {
    let mut s = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">"
    );
    for (i, (kind, target)) in list.iter().enumerate() {
        s.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{target}\"/>", i + 1));
    }
    s + "</Relationships>"
}

fn types(list: &[(&str, &str)]) -> String {
    let mut s = format!("{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>");
    for (part, kind) in list {
        s.push_str(&format!("<Override PartName=\"/{part}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>"));
    }
    s + "</Types>"
}

// ---------- reading the text ----------

/// `| a | b |` → its cells. The line between head and body gives an empty list.
fn cells(line: &str) -> Option<Vec<String>> {
    let l = line.trim();
    let inner = l.strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                out.last_mut()?.push('|');
            }
            '|' => out.push(String::new()),
            c => out.last_mut()?.push(c),
        }
    }
    let out: Vec<String> = out.iter().map(|c| c.trim().to_string()).collect();
    let rule = out
        .iter()
        .all(|c| c.contains('-') && c.chars().all(|x| matches!(x, '-' | ':' | ' ')));
    Some(if rule { Vec::new() } else { out })
}

/// Whether a line is read from right to left: its first letter decides.
fn from_right(s: &str) -> bool {
    s.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC))
}

/// **bold**, *slanted* and `code` as parts of a line: (text, bold, slanted, code).
fn parts(line: &str) -> Vec<(String, bool, bool, bool)> {
    let mut out: Vec<(String, bool, bool, bool)> = Vec::new();
    let (mut bold, mut slant, mut code) = (false, false, false);
    let mut text = String::new();
    let mut rest = line;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        // A mark counts only when it is closed again, and not inside a word or a sum (2 * 3).
        let mark = if code {
            "`"
        } else if rest.starts_with("**") {
            "**"
        } else if c == '*' {
            "*"
        } else if c == '`' {
            "`"
        } else {
            ""
        };
        let after = &rest[mark.len().max(c.len_utf8())..];
        let on = match mark {
            "**" => bold,
            "*" => slant,
            _ => code,
        };
        let turns = !mark.is_empty()
            && rest.starts_with(mark)
            && if on {
                true
            } else {
                let tight = after.chars().next().is_some_and(|n| !n.is_whitespace());
                tight && !before.is_alphanumeric() && after.contains(mark)
            };
        if turns {
            if !text.is_empty() {
                out.push((std::mem::take(&mut text), bold, slant, code));
            }
            match mark {
                "**" => bold = !bold,
                "*" => slant = !slant,
                _ => code = !code,
            }
            before = ' ';
            rest = after;
        } else {
            text.push(c);
            before = c;
            rest = &rest[c.len_utf8()..];
        }
    }
    if !text.is_empty() {
        out.push((text, bold, slant, code));
    }
    out
}

// ---------- Word ----------

fn runs(line: &str, all_bold: bool) -> String {
    let right = from_right(line);
    let mut s = String::new();
    for (text, bold, slant, code) in parts(line) {
        let mut p = String::new();
        if code {
            p.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        }
        if bold || all_bold {
            p.push_str("<w:b/><w:bCs/>");
        }
        if slant {
            p.push_str("<w:i/><w:iCs/>");
        }
        if right {
            p.push_str("<w:rtl/>");
        }
        s.push_str(&format!(
            "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
            if p.is_empty() {
                p
            } else {
                format!("<w:rPr>{p}</w:rPr>")
            },
            esc(&text)
        ));
    }
    s
}

fn paragraph(style: &str, list: Option<(u32, usize)>, line: &str) -> String {
    let mut p = String::new();
    if !style.is_empty() {
        p.push_str(&format!("<w:pStyle w:val=\"{style}\"/>"));
    }
    if let Some((id, level)) = list {
        p.push_str(&format!(
            "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
        ));
    }
    if from_right(line) {
        p.push_str("<w:bidi/>");
    }
    let p = if p.is_empty() {
        p
    } else {
        format!("<w:pPr>{p}</w:pPr>")
    };
    format!("<w:p>{p}{}</w:p>", runs(line, false))
}

fn table(rows: &[Vec<String>], headed: bool) -> String {
    let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let each = 9_000 / wide;
    let mut s = String::from("<w:tbl><w:tblPr>");
    if rows
        .first()
        .is_some_and(|r| r.iter().any(|c| from_right(c)))
    {
        s.push_str("<w:bidiVisual/>");
    }
    s.push_str("<w:tblW w:w=\"5000\" w:type=\"pct\"/><w:tblBorders>");
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        s.push_str(&format!(
            "<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFBFBF\"/>"
        ));
    }
    s.push_str("</w:tblBorders><w:tblCellMar><w:left w:w=\"100\" w:type=\"dxa\"/><w:right w:w=\"100\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>");
    s.push_str(&format!("<w:gridCol w:w=\"{each}\"/>").repeat(wide));
    s.push_str("</w:tblGrid>");
    for (i, row) in rows.iter().enumerate() {
        let head = headed && i == 0;
        s.push_str("<w:tr>");
        if head {
            s.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for n in 0..wide {
            let text = row.get(n).map_or("", String::as_str);
            let shade = if head {
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EDEDF7\"/>"
            } else {
                ""
            };
            let bidi = if from_right(text) { "<w:bidi/>" } else { "" };
            s.push_str(&format!("<w:tc><w:tcPr><w:tcW w:w=\"{each}\" w:type=\"dxa\"/>{shade}</w:tcPr><w:p><w:pPr>{bidi}<w:spacing w:before=\"40\" w:after=\"40\"/></w:pPr>{}</w:p></w:tc>", runs(text, head)));
        }
        s.push_str("</w:tr>");
    }
    // Word wants a paragraph after a table.
    s + "</w:tbl><w:p/>"
}

/// `- point`, `2. point` → (numbered, how deep, the text).
fn list_item(line: &str) -> Option<(bool, usize, &str)> {
    let t = line.trim_start();
    let deep = ((line.len() - t.len()) / 2).min(2);
    for mark in ["- ", "* ", "• "] {
        if let Some(r) = t.strip_prefix(mark) {
            return Some((false, deep, r.trim()));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        if let Some(r) = t[digits..]
            .strip_prefix(". ")
            .or_else(|| t[digits..].strip_prefix(") "))
        {
            return Some((true, deep, r.trim()));
        }
    }
    None
}

fn docx(text: &str) -> Result<Vec<u8>, String> {
    let mut body = String::new();
    let lines: Vec<&str> = text.lines().collect();
    // Every numbered list gets a number of its own, so that it starts at 1. 1 is for points.
    let (mut lists, mut counting) = (1u32, false);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if t.starts_with("```") {
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                body.push_str(&format!("<w:p><w:pPr><w:pStyle w:val=\"Code\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", esc(lines[i])));
                i += 1;
            }
            i += 1;
            counting = false;
            continue;
        }
        if cells(t).is_some() {
            let mut rows = Vec::new();
            let mut headed = false;
            while let Some(c) = lines.get(i).and_then(|l| cells(l)) {
                if c.is_empty() {
                    headed |= rows.len() == 1;
                } else {
                    rows.push(c);
                }
                i += 1;
            }
            body.push_str(&table(&rows, headed));
            counting = false;
            continue;
        }
        i += 1;
        if let Some((numbered, deep, words)) = list_item(line) {
            if numbered && !counting {
                lists += 1;
                counting = true;
            }
            let id = if numbered { lists } else { 1 };
            body.push_str(&paragraph("ListParagraph", Some((id, deep)), words));
            continue;
        }
        counting = false;
        let level = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && t[level..].starts_with(' ') {
            let style = format!("Heading{}", level.min(3));
            body.push_str(&paragraph(
                &style,
                None,
                t[level..].trim().trim_end_matches('#').trim(),
            ));
        } else if t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '*' | '_')) {
            body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BFBFBF\"/></w:pBdr></w:pPr></w:p>");
        } else if let Some(q) = t.strip_prefix("> ") {
            body.push_str(&paragraph("Quote", None, q));
        } else {
            body.push_str(&paragraph("", None, t));
        }
    }
    const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let heading = |n: u8, size: u32| {
        format!("<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"280\" w:after=\"100\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>", n - 1)
    };
    let styles = format!("{XML}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Arial\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"24\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>{}{}{}<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:ind w:left=\"567\"/></w:pPr><w:rPr><w:i/><w:iCs/><w:color w:val=\"595959\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F4F4F4\"/><w:spacing w:after=\"0\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:sz w:val=\"19\"/></w:rPr></w:style></w:styles>", heading(1, 34), heading(2, 28), heading(3, 24));
    let level = |n: usize, kind: &str, mark: &str| {
        format!("<w:lvl w:ilvl=\"{n}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{kind}\"/><w:lvlText w:val=\"{mark}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", 720 + n * 360)
    };
    let mut numbering = format!(
        "{XML}<w:numbering {W}><w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}{}{}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}{}{}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>",
        level(0, "bullet", "•"), level(1, "bullet", "◦"), level(2, "bullet", "▪"),
        level(0, "decimal", "%1."), level(1, "lowerLetter", "%2."), level(2, "lowerRoman", "%3.")
    );
    for n in 2..=lists {
        numbering.push_str(&format!("<w:num w:numId=\"{n}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num>"));
    }
    numbering.push_str("</w:numbering>");
    zip(&[
        (
            "[Content_Types].xml",
            types(&[
                ("word/document.xml", "wordprocessingml.document.main"),
                ("word/styles.xml", "wordprocessingml.styles"),
                ("word/numbering.xml", "wordprocessingml.numbering"),
            ]),
        ),
        ("_rels/.rels", rels(&[("officeDocument", "word/document.xml")])),
        ("word/document.xml", format!("{XML}<w:document {W}><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1304\" w:right=\"1304\" w:bottom=\"1304\" w:left=\"1304\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>")),
        ("word/_rels/document.xml.rels", rels(&[("styles", "styles.xml"), ("numbering", "numbering.xml")])),
        ("word/styles.xml", styles),
        ("word/numbering.xml", numbering),
    ])
}

// ---------- Excel ----------

/// One comma-separated line; quotes may hold commas.
fn comma_cells(line: &str, sep: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let Some(last) = out.last_mut() else { break };
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                last.push('"');
            }
            '"' if quoted || last.trim().is_empty() => quoted = !quoted,
            c if c == sep && !quoted => out.push(String::new()),
            c => last.push(c),
        }
    }
    out.iter().map(|c| c.trim().to_string()).collect()
}

fn rows_of(text: &str) -> Vec<Vec<String>> {
    let table: Vec<Vec<String>> = text
        .lines()
        .filter_map(cells)
        .filter(|r| !r.is_empty())
        .collect();
    if !table.is_empty() {
        return table;
    }
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim().starts_with("```"))
        .collect();
    let first = lines.first().copied().unwrap_or("");
    let sep = [',', '\t', ';']
        .into_iter()
        .max_by_key(|s| first.matches(*s).count())
        .unwrap_or(',');
    lines.into_iter().map(|l| comma_cells(l, sep)).collect()
}

/// 0 → A, 26 → AA.
fn column(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}

/// What a cell holds: a sum to work out, a number, or words.
fn cell(at: &str, text: &str, style: u8) -> String {
    let style = if style == 0 {
        String::new()
    } else {
        format!(" s=\"{style}\"")
    };
    if text.is_empty() {
        return String::new();
    }
    if let Some(f) = text.strip_prefix('=').filter(|f| safe_formula(f)) {
        return format!("<c r=\"{at}\"{style}><f>{}</f></c>", esc(f));
    }
    let plain = text.replace(',', "");
    // "0301…" is a phone number and "007" a code, not a sum of money.
    let code = plain.trim_start_matches('-').len() > 1
        && plain.trim_start_matches('-').starts_with('0')
        && !plain.trim_start_matches('-').starts_with("0.");
    let grouped = !text.contains(',')
        || text
            .trim_start_matches('-')
            .split('.')
            .next()
            .unwrap_or("")
            .split(',')
            .skip(1)
            .all(|g| (2..=3).contains(&g.len()));
    let number = plain.parse::<f64>().is_ok_and(f64::is_finite)
        && plain
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
        && plain.len() <= 15
        && !code
        && grouped;
    if number {
        return format!("<c r=\"{at}\"{style}><v>{plain}</v></c>");
    }
    format!(
        "<c r=\"{at}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
        esc(text)
    )
}

/// Only sums over the sheet itself: nothing that starts a program or calls out.
fn safe_formula(f: &str) -> bool {
    let up = f.to_ascii_uppercase();
    !f.is_empty()
        && f.len() < 300
        && !f.contains(['|', '!', '[', ']'])
        && ![
            "WEBSERVICE",
            "HYPERLINK",
            "FILTERXML",
            "CALL(",
            "EXEC",
            "IMPORT",
            "RTD(",
            "DDE",
        ]
        .iter()
        .any(|w| up.contains(w))
}

fn xlsx(text: &str) -> Result<Vec<u8>, String> {
    let rows = rows_of(text);
    if rows.is_empty() {
        return Err("Write the sheet as a table (| a | b |) or as comma-separated lines.".into());
    }
    let wide = rows.iter().map(Vec::len).max().unwrap_or(1);
    let mut cols = String::from("<cols>");
    for n in 0..wide {
        let longest = rows
            .iter()
            .filter_map(|r| r.get(n))
            .map(|c| c.chars().count())
            .max()
            .unwrap_or(0);
        cols.push_str(&format!(
            "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>",
            n + 1,
            (longest + 3).clamp(9, 60)
        ));
    }
    cols.push_str("</cols>");
    // A first line of words above other lines is the head.
    let head = rows.len() > 1
        && rows[0]
            .iter()
            .all(|c| c.parse::<f64>().is_err() && !c.starts_with('='));
    let mut data = String::new();
    for (i, r) in rows.iter().enumerate() {
        data.push_str(&format!("<row r=\"{}\">", i + 1));
        for (n, text) in r.iter().enumerate() {
            let clean: String = parts(text).into_iter().map(|p| p.0).collect();
            data.push_str(&cell(
                &format!("{}{}", column(n), i + 1),
                &clean,
                u8::from(head && i == 0),
            ));
        }
        data.push_str("</row>");
    }
    let view = format!(
        "<sheetViews><sheetView workbookViewId=\"0\"{}>{}</sheetView></sheetViews>",
        if rows[0].iter().any(|c| from_right(c)) {
            " rightToLeft=\"1\""
        } else {
            ""
        },
        if head {
            "<pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/>"
        } else {
            ""
        }
    );
    const S: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    zip(&[
        (
            "[Content_Types].xml",
            types(&[
                ("xl/workbook.xml", "spreadsheetml.sheet.main"),
                ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"),
                ("xl/styles.xml", "spreadsheetml.styles"),
            ]),
        ),
        ("_rels/.rels", rels(&[("officeDocument", "xl/workbook.xml")])),
        ("xl/workbook.xml", format!("{XML}<workbook {S} xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets><calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/></workbook>")),
        ("xl/_rels/workbook.xml.rels", rels(&[("worksheet", "worksheets/sheet1.xml"), ("styles", "styles.xml")])),
        ("xl/worksheets/sheet1.xml", format!("{XML}<worksheet {S}>{view}{cols}<sheetData>{data}</sheetData></worksheet>")),
        ("xl/styles.xml", format!("{XML}<styleSheet {S}><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill><fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFEDEDF7\"/></patternFill></fill></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs><cellXfs count=\"2\"><xf xfId=\"0\"/><xf xfId=\"0\" fontId=\"1\" fillId=\"2\" applyFont=\"1\" applyFill=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_become_bold_and_sums_stay_sums() {
        let bold: Vec<_> = parts("The **total** is 2 * 3 = `a*b` and *very* 5*4*3");
        let look: Vec<(&str, bool, bool, bool)> =
            bold.iter().map(|p| (p.0.as_str(), p.1, p.2, p.3)).collect();
        assert_eq!(
            look,
            [
                ("The ", false, false, false),
                ("total", true, false, false),
                (" is 2 * 3 = ", false, false, false),
                ("a*b", false, false, true),
                (" and ", false, false, false),
                ("very", false, true, false),
                (" 5*4*3", false, false, false),
            ]
        );
    }

    #[test]
    fn a_word_file_can_be_read_back() {
        let text = "# Offer <2027>\n\nDear **Ali** & Sara,\n\n- one\n- two\n\n1. first\n\n| Item | Price |\n|---|---|\n| Desk | 5,000 |\n\nموسم **اچھا** ہے";
        let bytes = from_text("docx", text).unwrap().unwrap();
        if let Some(dir) = std::env::var_os("NX_OFFICE_OUT") {
            // To open them in a real program: NX_OFFICE_OUT=/some/folder cargo test office
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("a.docx"), &bytes).unwrap();
            let sheet = "| Item | Price |\n|---|---|\n| Desk | 5,000 |\n| میز | 250.5 |\n| Total | =SUM(B2:B3) |";
            std::fs::write(dir.join("a.xlsx"), xlsx(sheet).unwrap()).unwrap();
        }
        let back = crate::context::extract_ooxml_or_odf_text(&bytes, true).unwrap();
        for part in [
            "Offer <2027>",
            "Dear Ali & Sara,",
            "two",
            "Desk",
            "5,000",
            "موسم اچھا ہے",
        ] {
            assert!(back.contains(part), "{part} in {back}");
        }
        assert!(!back.contains("**") && !back.contains('#'));
    }

    #[test]
    fn a_sheet_knows_numbers_codes_and_sums() {
        assert_eq!(cell("A1", "5,000", 0), "<c r=\"A1\"><v>5000</v></c>");
        assert_eq!(cell("A1", "-1.5", 0), "<c r=\"A1\"><v>-1.5</v></c>");
        for words in [
            "0301234567",
            "1,2",
            "2026-12-25",
            "1.2.3",
            "50%",
            "-",
            "12345678901234567890",
        ] {
            assert!(cell("A1", words, 0).contains("inlineStr"), "{words}");
        }
        assert_eq!(
            cell("B3", "=SUM(B1:B2)", 0),
            "<c r=\"B3\"><f>SUM(B1:B2)</f></c>"
        );
        for bad in [
            "=cmd|' /C calc'!A0",
            "=WEBSERVICE(\"https://x\")",
            "=HYPERLINK(\"x\")",
        ] {
            assert!(cell("A1", bad, 0).contains("inlineStr"), "{bad}");
        }
        assert_eq!(
            (column(0), column(25), column(26), column(701), column(702)),
            (
                "A".into(),
                "Z".into(),
                "AA".into(),
                "ZZ".into(),
                "AAA".into()
            )
        );
        assert_eq!(
            rows_of("Name,Note\nAli,\"a, \"\"b\"\"\""),
            [["Name", "Note"], ["Ali", "a, \"b\""]]
        );
        assert_eq!(
            rows_of("| A | B |\n|---|---|\n| 1 | x \\| y |"),
            [["A", "B"], ["1", "x | y"]]
        );
        assert!(from_text("xlsx", "").unwrap().is_err());
        assert!(from_text("pdf", "x").unwrap().is_err());
        assert!(from_text("md", "x").is_none());
    }
}
