use super::*;
use std::fmt::Write as _;

fn csv(text: &str) -> String {
    csv_page(text.as_bytes(), false, &look())
}

/// The numbered columns (from 1, row numbers first) a CSV page aligns
/// as numbers.
fn numeric_cols(page: &str) -> Vec<usize> {
    (1..=MAX_COLS + 1).filter(|n| page.contains(&format!(".grid td:nth-child({n}), .grid th:nth-child({n}) {{ text-align: right"))).collect()
}

#[test]
fn sniffing() {
    assert_eq!(sniff_delimiter(b"a,b,c\n1,2,3\n"), b',');
    assert_eq!(sniff_delimiter(b"a;b;c\n1,5;2,5;3\n"), b';');
    assert_eq!(sniff_delimiter(b"a\tb\tc\n1\t2\t3"), b'\t');
    assert_eq!(sniff_delimiter(b"\"a;b;c\",d\n\"1;2;3\",4\n"), b',');
    assert_eq!(sniff_delimiter(b"\"x,y\";z\r\n\"1,\n2\";3\r\n"), b';');
    assert_eq!(sniff_delimiter(b"one\ntwo\nthree\n"), b',');
    assert_eq!(sniff_delimiter(b""), b',');
    assert_eq!(
        sniff_delimiter(b"name;note\nann;hi, there\nbob;a, b, c\n"),
        b';'
    );
}

#[test]
fn csv_quoting_and_newlines() {
    let page = csv("name,note\n\"Smith, J\",\"line 1\nline 2\"\n\"say \"\"hi\"\"\",x\r\n");
    let g = grid(&page);
    assert_eq!(g[0], ["name", "note"]);
    assert_eq!(g[1][0], "Smith, J");
    assert_eq!(g[1][1], "line 1\nline 2");
    assert_eq!(g[2], ["say &quot;hi&quot;", "x"]);
    assert!(page.contains("<thead><tr><th></th>"));
    assert!(page.contains("<tr><td>2</td>"));
    // Ragged rows and invalid UTF-8.
    let page = csv_page(b"a,b,c\n1\n\xff,2,3,4\n", false, &look());
    let g = grid(&page);
    assert_eq!(g[0], ["a", "b", "c", ""]);
    assert_eq!(g[1], ["1", "", "", ""]);
    assert_eq!(g[2], ["\u{fffd}", "2", "3", "4"]);
    // TSV, semicolons.
    let g = grid(&csv_page(b"a\tb,c\n1\t2,3\n", true, &look()));
    assert_eq!(g[1], ["1", "2,3"]);
    let g = grid(&csv("a;b\n1;2\n"));
    assert_eq!(g[1], ["1", "2"]);
    // Header only, empty.
    assert_eq!(grid(&csv("a,b\n")).len(), 1);
    for empty in ["", "\n\n"] {
        let page = csv(empty);
        assert!(page.contains("<h1>Empty file</h1>"), "{page}");
    }
}

#[test]
fn numbers() {
    for n in [
        "1",
        "-2",
        "+3.5",
        "1,234",
        "12,345,678.9",
        ".5",
        "1e9",
        "2.5E-3",
        "45%",
        "-0.5%",
        " 7 ",
    ] {
        assert!(is_number(n), "{n}");
    }
    for n in [
        "", "-", "1,23", "12,3456", "1.2.3", "abc", "1e", "e5", "1.", "1 000", "$5", "0x1F",
        "%",
    ] {
        assert!(!is_number(n), "{n}");
    }
    let page = csv("id,name,price,code\n1,a,\"1,200.50\",A1\n2,b,,7\n10,c,-3%,8\n");
    // id and price, after the row numbers.
    assert_eq!(numeric_cols(&page), [2, 4]);
    assert!(page.contains("<th>id</th><th>name</th><th>price</th><th>code</th>"));
    assert!(page.contains("<td>1,200.50</td>"));
    // Only an empty column is not numeric.
    let page = csv("a,b\n1,\n2,\n");
    assert_eq!(numeric_cols(&page), [2], "{page}");
}

#[test]
fn caps() {
    let mut text = String::from("h\n");
    for i in 0..MAX_ROWS + 123 {
        let _ = writeln!(text, "{i}");
    }
    let page = csv(&text);
    assert_eq!(grid(&page).len(), MAX_ROWS + 1);
    assert!(
        page.contains("<p class=\"foot\">Showing the first 5,000 of 5,123 rows</p>"),
        "footer"
    );

    let wide: Vec<String> = (0..MAX_COLS + 40).map(|i| format!("c{i}")).collect();
    let page = csv(&format!("{}\n{}\n", wide.join(","), wide.join(",")));
    let g = grid(&page);
    assert_eq!(g[0].len(), MAX_COLS);
    assert_eq!(g[0][MAX_COLS - 1], format!("c{}", MAX_COLS - 1));
    assert!(page.contains("<p class=\"foot\">Showing the first 200 of 240 columns</p>"));

    // A long cell shows its start, and up to 2,000 characters in its
    // tooltip.
    let long = "x".repeat(100_000);
    let page = csv(&format!("h\n{long}\n"));
    let g = grid(&page);
    assert_eq!(g[1][0], format!("{}…", "x".repeat(MAX_CELL_CHARS)));
    assert!(page.contains(&format!("title=\"{}…\"", "x".repeat(MAX_TITLE_CHARS))));
    assert!(page.len() < 16 << 10, "{}", page.len());
    // Text past the budget is cut, and the rows after it left out.
    let cell = "x".repeat(3_000);
    let mut text = String::from("h\n");
    for _ in 0..400 {
        let _ = writeln!(text, "{cell}");
    }
    let page = csv(&text);
    let g = grid(&page);
    let shown = g.len() - 1;
    assert!((200..400).contains(&shown), "{shown}");
    assert!(g.last().unwrap()[0].ends_with('…'));
    assert!(page.contains(&format!("Showing the first {shown} of 400 rows; cell text was cut at 1 MB")));
    assert!(page.len() < (MAX_CELL_TEXT + (100 << 10)), "{}", page.len());

    assert!(!csv("a\n1\n").contains("class=\"foot\""));
}

#[test]
fn footers() {
    assert_eq!(csv_footer(10, 10, 3, 3, false), None);
    assert_eq!(
        csv_footer(5_000, 81_220, 3, 3, false).unwrap(),
        "Showing the first 5,000 of 81,220 rows"
    );
    assert_eq!(
        csv_footer(5_000, 81_220, 200, 340, false).unwrap(),
        "Showing the first 5,000 of 81,220 rows and the first 200 of 340 columns"
    );
    assert_eq!(
        csv_footer(10, 10, 200, 340, false).unwrap(),
        "Showing the first 200 of 340 columns"
    );
    assert_eq!(
        csv_footer(10, 10, 3, 3, true).unwrap(),
        "Cell text was cut at 1 MB"
    );
    assert_eq!(
        csv_footer(900, 1_234_567, 200, 201, true).unwrap(),
        "Showing the first 900 of 1,234,567 rows and the first 200 of 201 columns; cell text was cut at 1 MB"
    );
    assert_eq!(
        csv_footer(0, 1, 1, 1, false).unwrap(),
        "Showing the first 0 of 1 row"
    );
}

#[test]
fn hostile_csv_and_names() {
    let page =
        csv("</td><script>alert(1)</script>,\"\"\"><img src=x onerror=alert(1)>\"\n1,2\n");
    let b = body(&page);
    assert!(!b.contains("<script") && !b.contains("<img"), "{b}");
    assert!(b.contains("&lt;/td&gt;&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(b.contains("&quot;&gt;&lt;img src=x onerror=alert(1)&gt;"));

    let file = Path::new("/tmp/a\"<b>.png");
    let page = image_page("a\"<b>.png", file, Some((2, 3)), 10, &look());
    assert!(!page.contains("a\"<b>"), "{page}");
    assert!(page.contains("<title>a&quot;&lt;b&gt;.png</title>"));
    assert!(page.contains("alt=\"a&quot;&lt;b&gt;.png\""));
    assert!(page.contains("src=\"nyx-file:///private/tmp/a%22%3Cb%3E.png?k="), "{page}");
    let page = notice_page("<x>", "\"y\" & 'z'", &look());
    assert!(
        page.contains("<h1>&lt;x&gt;</h1>")
            && page.contains("<p>&quot;y&quot; &amp; &#39;z&#39;</p>")
    );
    // A hostile font name stays inside its CSS string and the style element.
    let mut l = look();
    l.mono = "x\"; } </style><script>alert(1)</script>".into();
    let page = markdown_page("hi", &l);
    assert!(
        !page.contains("<script") && page.matches("</style>").count() == 1,
        "{page}"
    );
}

/// The rows past those shown are counted without reading them as CSV,
/// and come out as the CSV reader counts them.
#[test]
fn rows_past_the_caps_are_counted_right() {
    let tails = [
        "a,b\n",
        "\"q,\nuoted\",2\r\n",
        "\n\n",
        "x,\"say \"\"hi\"\"\n\",z,w\n",
        "5\" pipe,b\n",
        "\r",
        "last,no,end",
    ];
    for skip in 0..tails.len() {
        let mut text = String::from("h1,h2\n");
        for i in 0..MAX_ROWS * 2 + 777 {
            text.push_str(tails[(i + skip) % tails.len()]);
        }
        let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
        let mut want_cols = 0;
        let want = reader.byte_records().map(|r| want_cols = want_cols.max(r.unwrap().len())).count() - 1;
        let table = read_table(text.as_bytes(), b',', &AtomicBool::new(false)).unwrap();
        assert_eq!(table.rows.len(), MAX_ROWS, "{skip} {} {} {}", table.total_rows, table.total_cols, table.text_cut);
        assert_eq!((table.total_rows, table.total_cols), (want, want_cols), "{skip}");
    }
}

#[test]
fn wide_tables_show_fewer_rows() {
    let row: Vec<String> = (0..100).map(|i| i.to_string()).collect();
    let row = row.join(",");
    let text: String = std::iter::repeat_n(format!("{row}\n"), 2_001).collect();
    let page = csv(&text);
    assert_eq!(grid(&page).len() - 1, MAX_CELLS / 100);
    assert!(page.contains("Showing the first 500 of 2,000 rows"), "footer");
    // A wide row late in the shown part counts for the rows before.
    let mut text = String::from("h\n");
    for _ in 0..1_000 {
        text.push_str("1\n");
    }
    text.push_str(&format!("{}\n", vec!["x"; 200].join(",")));
    let page = csv(&text);
    assert_eq!(grid(&page).len() - 1, MAX_CELLS / 200);
    assert!(page.contains("Showing the first 250 of 1,001 rows"));
}

/// What makes a CSV page cheap to scroll: one sticky header, nothing
/// sticky per row, chunks WebKit may skip, an opaque page.
#[test]
fn csv_pages_are_cheap_to_scroll() {
    let mut text = String::from("a,b\n");
    for i in 0..1_000 {
        let _ = writeln!(text, "{i},x");
    }
    let page = csv(&text);
    let b = body(&page);
    assert_eq!(b.matches("class=\"hd\"").count(), 1);
    assert_eq!(page.matches("position: sticky").count(), 1, "one sticky rule");
    assert!(!b.contains("class=\"row\""));
    assert_eq!(b.matches("<div class=\"ch\"").count(), 1_000_usize.div_ceil(CHUNK_ROWS));
    assert!(b.contains("contain-intrinsic-size: auto "));
    assert!(page.contains("body.csv { background: rgb(var(--bg)); }"));
    assert!(page.contains("table-layout: fixed"));
    // Row numbers go on across chunks.
    assert!(b.contains("<tr><td>201</td>") && b.contains("<tr><td>1000</td>"));
}

#[test]
fn huge_csv_is_a_notice() {
    let p = tmp("big.csv");
    let f = File::create(&p).unwrap();
    f.set_len(MAX_CSV + 1).unwrap();
    let page = page_of(&p, Kind::Csv);
    assert!(page.contains("Too large to preview") && page.contains("CSV is previewed up to 256 MB."), "{page}");
    std::fs::remove_file(&p).unwrap();
}

/// Size of the page of a CSV at the caps, and what it costs to make.
/// Prints; asserts only that the page stays small.
#[test]
#[ignore = "measurement: run with --ignored --nocapture"]
fn csv_at_the_caps_size_and_time() {
    use std::time::Instant;
    for cols in [10usize, 50, 200] {
        let mut text = String::new();
        for r in 0..=MAX_ROWS {
            let row: Vec<String> = (0..cols).map(|c| if r == 0 { format!("col{c}") } else { format!("{}", r * c) }).collect();
            text.push_str(&row.join(","));
            text.push('\n');
        }
        let t = Instant::now();
        let page = csv_page(text.as_bytes(), false, &look());
        let cells = page.matches("<td").count();
        eprintln!(
            "csv {cols} cols: source {} KB, page {} KB, {} cells, sticky elements {}, made in {:?}",
            text.len() >> 10,
            page.len() >> 10,
            cells,
            page.matches("class=\"hd\"").count(),
            t.elapsed()
        );
        assert!(page.len() < 2_500 << 10);
    }
}
