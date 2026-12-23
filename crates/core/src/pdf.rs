//! Rows of text as a PDF, in the fixed-width faces every PDF reader has.
//!
//! Nothing is embedded and nothing is measured: every character is 0.6 of
//! the type size wide, so a row of [`COLUMNS`] characters fills the line.
//! The price is that only the characters of Windows-1252 can be shown.

use crate::{Error, Result};

/// Characters to a row and rows to a page.
pub const COLUMNS: usize = 84;
pub const ROWS: usize = 54;

/// US Letter, in points.
const PAGE: (u32, u32) = (612, 792);
const MARGIN: u32 = 54;
const TYPE_SIZE: u32 = 10;
const LEADING: u32 = 12;

/// One line of a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    pub bold: bool,
}

impl Row {
    pub fn plain(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            bold: false,
        }
    }

    pub fn bold(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            bold: true,
        }
    }
}

/// The Windows-1252 byte for a character, if it has one.
fn byte_of(c: char) -> Option<u8> {
    const UPPER: [(char, u8); 27] = [
        ('€', 0x80),
        ('‚', 0x82),
        ('ƒ', 0x83),
        ('„', 0x84),
        ('…', 0x85),
        ('†', 0x86),
        ('‡', 0x87),
        ('ˆ', 0x88),
        ('‰', 0x89),
        ('Š', 0x8A),
        ('‹', 0x8B),
        ('Œ', 0x8C),
        ('Ž', 0x8E),
        ('‘', 0x91),
        ('’', 0x92),
        ('“', 0x93),
        ('”', 0x94),
        ('•', 0x95),
        ('–', 0x96),
        ('—', 0x97),
        ('˜', 0x98),
        ('™', 0x99),
        ('š', 0x9A),
        ('›', 0x9B),
        ('œ', 0x9C),
        ('ž', 0x9E),
        ('Ÿ', 0x9F),
    ];
    match c as u32 {
        0x20..=0x7E | 0xA0..=0xFF => Some(c as u8),
        _ => UPPER.iter().find(|(known, _)| *known == c).map(|(_, b)| *b),
    }
}

/// `text` as a PDF string, in brackets.
fn string(text: &str) -> Result<Vec<u8>> {
    let mut out = vec![b'('];
    for c in text.chars() {
        let byte = byte_of(c).ok_or_else(|| {
            Error::Export(format!(
                "a PDF made here cannot show the character {c:?} (U+{:04X}). \
                 Export a text file instead, which shows every kind of writing.",
                c as u32
            ))
        })?;
        if matches!(byte, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out.push(b')');
    Ok(out)
}

/// What is drawn on one page: its rows, and `foot` with the page number
/// under them.
fn page(rows: &[Row], foot: &str, number: usize, of: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let top = PAGE.1 - MARGIN - TYPE_SIZE;
    out.extend(format!("BT\n{LEADING} TL\n{MARGIN} {top} Td\n").bytes());
    let mut bold = None;
    for row in rows {
        if bold != Some(row.bold) {
            let face = if row.bold { "F2" } else { "F1" };
            out.extend(format!("/{face} {TYPE_SIZE} Tf\n").bytes());
            bold = Some(row.bold);
        }
        if !row.text.is_empty() {
            out.extend(string(&row.text)?);
            out.extend(b" Tj");
        }
        out.extend(b" T*\n");
    }
    out.extend(b"ET\n");

    let numbered = format!("Page {number} of {of}");
    let room = COLUMNS.saturating_sub(numbered.len() + 2);
    let kept: String = foot.chars().take(room).collect();
    let gap = COLUMNS - numbered.len() - kept.chars().count();
    let line = format!("{kept}{}{numbered}", " ".repeat(gap));
    out.extend(format!("BT\n/F1 {TYPE_SIZE} Tf\n{MARGIN} {} Td\n", MARGIN - 18).bytes());
    out.extend(string(&line)?);
    out.extend(b" Tj\nET\n");
    Ok(out)
}

/// A PDF of `rows`, [`ROWS`] to a page, each page ending with `foot` and
/// its number. A row longer than [`COLUMNS`] runs off the page; a character
/// outside Windows-1252 is [`Error::Export`].
pub fn render(rows: &[Row], title: &str, foot: &str) -> Result<Vec<u8>> {
    let pages: Vec<&[Row]> = if rows.is_empty() {
        vec![&[]]
    } else {
        rows.chunks(ROWS).collect()
    };

    // Objects 1 to 5 are fixed; then a page and what is drawn on it, in turn.
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 6 + 2 * i))
        .collect();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .into_bytes(),
    );
    for face in ["Courier", "Courier-Bold"] {
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{face} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes(),
        );
    }
    let mut info = b"<< /Title ".to_vec();
    info.extend(string(title)?);
    info.extend(b" >>");
    objects.push(info);
    for (i, rows) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                PAGE.0,
                PAGE.1,
                7 + 2 * i
            )
            .into_bytes(),
        );
        let drawn = page(rows, foot, i + 1, pages.len())?;
        let mut stream = format!("<< /Length {} >>\nstream\n", drawn.len()).into_bytes();
        stream.extend(drawn);
        stream.extend(b"endstream");
        objects.push(stream);
    }

    // The second line tells programs that move files about that this one is
    // not plain text.
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    Ok(out)
}
