use plainview_core::pdf::{render, Row, ROWS};
use plainview_core::Error;

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rows(count: usize) -> Vec<Row> {
    (0..count).map(|i| Row::plain(format!("row {i}"))).collect()
}

/// Checks the table at the end that says where each object begins, and
/// answers how many objects there are.
fn objects(pdf: &[u8]) -> usize {
    let text = String::from_utf8_lossy(pdf);
    let tail = &text[text.rfind("startxref\n").unwrap() + 10..];
    let xref: usize = tail.lines().next().unwrap().parse().unwrap();
    assert_eq!(tail.lines().nth(1), Some("%%EOF"));
    assert!(pdf[xref..].starts_with(b"xref\n0 "));

    let table = String::from_utf8_lossy(&pdf[xref..]).into_owned();
    let mut lines = table.lines().skip(1);
    let count: usize = lines.next().unwrap()[2..].parse().unwrap();
    assert_eq!(lines.next(), Some("0000000000 65535 f "));
    for number in 1..count {
        let entry = lines.next().unwrap();
        assert_eq!(entry.len(), 19, "{entry:?}");
        assert!(entry.ends_with(" 00000 n "));
        let offset: usize = entry[..10].parse().unwrap();
        let wanted = format!("{number} 0 obj\n");
        assert!(
            pdf[offset..].starts_with(wanted.as_bytes()),
            "object {number}"
        );
    }
    assert!(table.contains(&format!("/Size {count} ")));
    count - 1
}

#[test]
fn a_pdf_is_well_formed_and_has_a_page_for_every_54_rows() {
    for (count, pages) in [(0, 1), (1, 1), (ROWS, 1), (ROWS + 1, 2), (3 * ROWS, 3)] {
        let pdf = render(&rows(count), "Title", "Foot").unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        // A catalogue, the pages, two faces, the title, and two for each page.
        assert_eq!(objects(&pdf), 5 + 2 * pages);
        assert!(find(&pdf, format!("/Count {pages} ").as_bytes()).is_some());
        let last = format!("Page {pages} of {pages})");
        assert!(find(&pdf, last.as_bytes()).is_some());
    }
}

#[test]
fn every_stream_is_as_long_as_it_says() {
    let pdf = render(&rows(ROWS + 3), "Title", "Foot").unwrap();
    let mut from = 0;
    let mut seen = 0;
    while let Some(at) = find(&pdf[from..], b"<< /Length ") {
        let start = from + at + 11;
        let digits = find(&pdf[start..], b" ").unwrap();
        let length: usize = String::from_utf8_lossy(&pdf[start..start + digits])
            .parse()
            .unwrap();
        let body = start + find(&pdf[start..], b"stream\n").unwrap() + 7;
        assert!(pdf[body + length..].starts_with(b"endstream"));
        from = body + length;
        seen += 1;
    }
    assert_eq!(seen, 2);
}

#[test]
fn text_is_escaped_and_written_in_windows_1252() {
    let rows = [
        Row::bold("Heading (one) \\ two"),
        Row::plain("Señor said \u{201c}no\u{201d} \u{2014} twice\u{2026}"),
        Row::plain(""),
    ];
    let pdf = render(&rows, "A (title)", "Case").unwrap();
    assert!(find(&pdf, b"/F2 10 Tf\n(Heading \\(one\\) \\\\ two) Tj T*\n").is_some());
    assert!(find(
        &pdf,
        b"/F1 10 Tf\n(Se\xF1or said \x93no\x94 \x97 twice\x85) Tj T*\n T*\n"
    )
    .is_some());
    assert!(find(&pdf, b"/Title (A \\(title\\))").is_some());
    assert!(find(&pdf, b"/BaseFont /Courier-Bold /Encoding /WinAnsiEncoding").is_some());
}

#[test]
fn writing_outside_windows_1252_is_refused_by_name() {
    for (text, named) in [
        ("Привет", "'П'"),
        ("こんにちは", "'こ'"),
        ("tab\there", "'\\t'"),
    ] {
        for attempt in [
            render(&[Row::plain(text)], "Title", "Foot"),
            render(&[], text, "Foot"),
            render(&[], "Title", text),
        ] {
            match attempt {
                Err(Error::Export(why)) => assert!(why.contains(named), "{why}"),
                other => panic!("expected a refusal, got {:?}", other.map(|p| p.len())),
            }
        }
    }
}

#[test]
fn a_long_foot_gives_way_to_the_page_number() {
    let pdf = render(&rows(1), "Title", &"f".repeat(200)).unwrap();
    assert!(find(&pdf, b"f  Page 1 of 1) Tj").is_some());
    assert!(find(&pdf, &[b'f'; 73]).is_none());
}
