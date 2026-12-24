use super::*;

/// A UTF-8 BOM must not end up in the first header cell.
#[test]
fn csv_bom_is_dropped() {
    let page = csv_page(b"\xef\xbb\xbfname,age\nann,3\n", false, &look());
    assert!(page.contains("<th>name</th>"), "{}", &page[page.find("<thead>").unwrap()..page.find("</thead>").unwrap()]);
}

fn utf16(text: &str, le: bool, bom: bool) -> Vec<u8> {
    let mut bytes = match (bom, le) {
        (false, _) => vec![],
        (true, true) => vec![0xff, 0xfe],
        (true, false) => vec![0xfe, 0xff],
    };
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
    }
    bytes
}

/// Excel's "Unicode text" export: UTF-16LE with a BOM, tab-separated.
#[test]
fn utf16_csv_is_read_as_text() {
    let text = "name\tage\r\nann\t3\r\n";
    let page = csv_page(&utf16(text, true, true), true, &look());
    assert!(page.contains(">name</th>") && page.contains(">ann</td>"), "{}", &page[page.find("<table").unwrap()..]);
    // Big endian, the separator guessed; letters past the BMP.
    let page = csv_page(&utf16("名前;emoji\n\u{1F600};x\n", false, true), false, &look());
    assert_eq!(grid(&page), [["名前", "emoji"], ["\u{1F600}", "x"]]);
    // Without a BOM, mostly ASCII.
    let page = csv_page(&utf16("name;note\nann;hi \u{1F600}\nbob;x\n", true, false), false, &look());
    assert_eq!(grid(&page), [["name", "note"], ["ann", "hi \u{1F600}"], ["bob", "x"]]);
    // Markdown too.
    let dir = tmp("utf16");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("u.md");
    std::fs::write(&p, utf16("# Tiêu đề\n", true, true)).unwrap();
    assert!(page_of(&p, Kind::Markdown).contains("<h1 id=\"tiêu-đề\">Tiêu đề</h1>"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn encodings_are_told_by_their_start() {
    assert_eq!(encoding(b"\xEF\xBB\xBFa"), Encoding::Utf8 { bom: 3 });
    assert_eq!(encoding(b"\xFF\xFEa\0"), Encoding::Utf16 { le: true, bom: 2 });
    assert_eq!(encoding(b"\xFE\xFF\0a"), Encoding::Utf16 { le: false, bom: 2 });
    assert_eq!(encoding(&utf16("a,b\n1,2\n", true, false)), Encoding::Utf16 { le: true, bom: 0 });
    assert_eq!(encoding(&utf16("a,b\n1,2\n", false, false)), Encoding::Utf16 { le: false, bom: 0 });
    for utf8 in [&b"a,b\n1,2\n"[..], b"", b"a", "ảnh,mèo\n".as_bytes(), b"a\0b,c,d,e\n"] {
        assert_eq!(encoding(utf8), Encoding::Utf8 { bom: 0 }, "{utf8:?}");
    }
    assert_eq!(file_text(&utf16("hi \u{1F600}", false, true)), "hi \u{1F600}");
    // A broken pair and a lone byte.
    assert_eq!(utf16_text(&[0x3D, 0xD8, b'a', 0, b'b'], true), "\u{FFFD}a\u{FFFD}");
}

/// Streamed a few bytes at a time, pairs split anywhere.
#[test]
fn utf16_streams_as_utf8() {
    struct Drip<'a>(&'a [u8], usize);
    impl Read for Drip<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.1.min(self.0.len()).min(buf.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }
    let text: String = (0..500).map(|i| format!("{i},ả,\u{1F600}\n")).collect();
    for le in [true, false] {
        let bytes = utf16(&text, le, false);
        for step in [1, 2, 3, 5, 4096] {
            let mut out = String::new();
            Utf16::new(Drip(&bytes, step), le).read_to_string(&mut out).unwrap();
            assert_eq!(out, text, "{le} {step}");
        }
    }
}
