use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

// CSV.

/// Full HTML document for CSV/TSV bytes; `tab` true for .tsv (tab-separated, no sniffing).
#[cfg(test)]
pub fn csv_page(bytes: &[u8], tab: bool, look: &Look) -> String {
    let title = if tab { "TSV" } else { "CSV" };
    let sample = &bytes[..bytes.len().min(SNIFF_BYTES)];
    csv_doc(sample, &bytes[sample.len()..], tab, title, look, &AtomicBool::new(false))
}

/// What was read of a CSV file.
pub(super) struct Table {
    header: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
    /// Data rows in the file.
    pub(super) total_rows: usize,
    /// The widest row's width, header included.
    pub(super) total_cols: usize,
    pub(super) text_cut: bool,
}

/// Hands what it reads on, keeping the last piece: once the CSV reader
/// stops, what it read ahead and did not use is the end of that piece.
struct Feed<R> {
    inner: R,
    last: Vec<u8>,
    handed: u64,
}

impl<R: Read> Read for Feed<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.last.clear();
        self.last.extend_from_slice(&buf[..n]);
        self.handed += n as u64;
        Ok(n)
    }
}

/// Counts the CSV records in what it is given, and the fields of the
/// widest, as the CSV reader would split them (quotes, `""`, CR, LF or
/// CRLF line ends, blank lines skipped), without keeping any text.
struct Counter {
    delimiter: u8,
    state: Field,
    /// The line has anything on it.
    any: bool,
    fields: usize,
    records: usize,
    widest: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Start,
    Plain,
    Quoted,
    /// A quote in a quoted field: its end, or the first of `""`.
    Quote,
}

impl Counter {
    fn new(delimiter: u8) -> Self {
        Counter { delimiter, state: Field::Start, any: false, fields: 1, records: 0, widest: 0 }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            match (self.state, b) {
                (Field::Quoted, b'"') => self.state = Field::Quote,
                (Field::Quoted, _) => {}
                (Field::Quote, b'"') => self.state = Field::Quoted,
                (Field::Start, b'"') => {
                    self.state = Field::Quoted;
                    self.any = true;
                }
                (_, b'\r' | b'\n') => self.end_line(),
                (_, d) if d == self.delimiter => {
                    self.state = Field::Start;
                    self.fields += 1;
                    self.any = true;
                }
                _ => {
                    self.state = Field::Plain;
                    self.any = true;
                }
            }
        }
    }

    fn end_line(&mut self) {
        if self.any {
            self.records += 1;
            self.widest = self.widest.max(self.fields);
        }
        self.state = Field::Start;
        self.any = false;
        self.fields = 1;
    }

    /// Records and the widest, the last line counted if it has no end.
    fn finish(mut self) -> (usize, usize) {
        if self.state != Field::Quoted {
            self.end_line();
        } else if self.any {
            self.records += 1;
            self.widest = self.widest.max(self.fields);
        }
        (self.records, self.widest)
    }
}

/// Reads the rows shown, then only counts the rest. `None` for an empty
/// file, or once `stop` is set.
pub(super) fn read_table(input: impl Read, delimiter: u8, stop: &AtomicBool) -> Option<Table> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(Feed { inner: input, last: Vec::new(), handed: 0 });
    let mut record = csv::ByteRecord::new();
    let mut budget = MAX_CELL_TEXT;
    let mut text_cut = false;
    let cells = |record: &csv::ByteRecord, budget: &mut usize, cut: &mut bool| {
        record
            .iter()
            .take(MAX_COLS)
            .map(|field| cell_text(field, budget, cut))
            .collect::<Vec<_>>()
    };
    if !matches!(reader.read_byte_record(&mut record), Ok(true)) {
        return None;
    }
    let header = cells(&record, &mut budget, &mut text_cut);
    let mut total_cols = record.len();
    let mut rows = Vec::new();
    let mut shown_cells = 0;
    let mut total_rows = 0;
    // Rows are read whole while they may be shown.
    let mut full = false;
    while !full {
        if total_rows % 1024 == 0 && stop.load(Ordering::Relaxed) {
            return None;
        }
        match reader.read_byte_record(&mut record) {
            Ok(true) => {}
            _ => break,
        }
        total_rows += 1;
        total_cols = total_cols.max(record.len());
        let width = record.len().min(MAX_COLS);
        if rows.len() < MAX_ROWS && !text_cut && shown_cells + width <= MAX_CELLS {
            shown_cells += width;
            rows.push(cells(&record, &mut budget, &mut text_cut));
        } else {
            full = true;
        }
    }
    if full {
        // The rest is only counted: what the reader read ahead first,
        // then the input itself.
        let at = reader.position().byte();
        let mut feed = reader.into_inner();
        let ahead = (feed.handed - at) as usize;
        let mut counter = Counter::new(delimiter);
        if ahead <= feed.last.len() {
            counter.feed(&feed.last[feed.last.len() - ahead..]);
            let mut buf = vec![0u8; 256 << 10];
            loop {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                match feed.inner.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => counter.feed(&buf[..n]),
                }
            }
            let (records, widest) = counter.finish();
            total_rows += records;
            total_cols = total_cols.max(widest);
        }
    }
    // Rows read before a wider one came may not all fit with its width.
    let cols = total_cols.clamp(1, MAX_COLS);
    rows.truncate((MAX_CELLS / cols).max(1));
    Some(Table {
        header,
        rows,
        total_rows,
        total_cols,
        text_cut,
    })
}

/// A cell's text, lossy UTF-8 with CRLF made LF, its cost (its length as
/// escaped) taken from the budget; cut where the budget ends.
fn cell_text(field: &[u8], budget: &mut usize, cut: &mut bool) -> String {
    if *budget == 0 {
        *cut = true;
        return String::new();
    }
    let text = String::from_utf8_lossy(field);
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text.into_owned()
    };
    // What the page holds of it: shown, and in the tooltip.
    let mut text = text;
    if let Some((at, _)) = text.char_indices().nth(MAX_TITLE_CHARS) {
        text.truncate(at);
        text.push('…');
    }
    let cost = |t: &str| t.len() + t.bytes().filter(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\'')).count() * 5;
    let shown_cost = cost(&text) * if text.chars().nth(MAX_CELL_CHARS).is_some() { 2 } else { 1 };
    if shown_cost <= *budget {
        *budget -= shown_cost;
        return text;
    }
    let mut end = (*budget).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    *budget = 0;
    *cut = true;
    format!("{}…", &text[..end])
}

/// A number as spreadsheets show them: optional sign, digits with optional
/// thousands separators, optional decimals, optional exponent, optional `%`.
pub(super) fn is_number(text: &str) -> bool {
    let s = text.trim();
    let s = s.strip_suffix('%').unwrap_or(s);
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(at) => (&s[..at], Some(&s[at + 1..])),
        None => (s, None),
    };
    if let Some(e) = exponent {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    let (int, frac) = match mantissa.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (mantissa, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let int_ok = if int.contains(',') {
        let mut groups = int.split(',');
        let first = groups.next().unwrap_or("");
        digits(first) && first.len() <= 3 && groups.all(|g| g.len() == 3 && digits(g))
    } else {
        int.is_empty() || digits(int)
    };
    match frac {
        Some(f) => int_ok && digits(f),
        None => int_ok && !int.is_empty(),
    }
}

/// The CSV page of a file that starts with `sample` and goes on with
/// `rest`, in UTF-8 or UTF-16 (see `encoding`). Gives up early once `stop`
/// is set.
pub(super) fn csv_doc(sample: &[u8], rest: impl Read, tab: bool, title: &str, look: &Look, stop: &AtomicBool) -> String {
    let (text, input): (Cow<[u8]>, Box<dyn Read + '_>) = match encoding(sample) {
        Encoding::Utf8 { bom } => (Cow::Borrowed(&sample[bom..]), Box::new((&sample[bom..]).chain(rest))),
        Encoding::Utf16 { le, bom } => {
            let raw = &sample[bom..];
            let text = utf16_text(&raw[..raw.len() & !1], le).into_bytes();
            (Cow::Owned(text), Box::new(Utf16::new(raw.chain(rest), le)))
        }
    };
    // A sample cut short loses its last line, which may be cut too.
    let text = match text.iter().rposition(|&b| b == b'\n') {
        Some(at) if sample.len() == SNIFF_BYTES => &text[..=at],
        _ => &text[..],
    };
    let delimiter = if tab { b'\t' } else { sniff_delimiter(text) };
    let Some(table) = read_table(input, delimiter, stop) else {
        return notice_doc(title, "Empty file", "There is nothing to show.", look);
    };
    let cols = table.total_cols.min(MAX_COLS);
    let numeric: Vec<bool> = (0..cols)
        .map(|c| {
            let mut any = false;
            let all = table.rows.iter().all(|row| match row.get(c) {
                Some(cell) if !cell.trim().is_empty() => {
                    any = true;
                    is_number(cell)
                }
                _ => true,
            });
            any && all
        })
        .collect();
    // Column widths in characters, from what is shown in them.
    let width = |text: &str| text.split('\n').map(|l| l.chars().take(MAX_COL_CHARS).count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            let head = table.header.get(c).map_or(0, |h| width(h));
            table.rows.iter().filter_map(|r| r.get(c)).map(|t| width(t)).fold(head, usize::max).clamp(1, MAX_COL_CHARS)
        })
        .collect();
    let number_width = table.rows.len().max(1).to_string().len();

    let mut body = String::with_capacity((table.rows.len() * (cols + 1) * 12).min(MAX_CELL_TEXT * 3) + 4096);
    // The columns, once for every table of the page: widths, and numbers
    // to the right.
    body.push_str("<style>\n");
    // One character of room in each column: the font's `ch` and the width
    // its glyphs really take differ by a fraction, which would cut the
    // longest cell.
    let all: usize = widths.iter().sum::<usize>() + number_width + cols + 1;
    let _ = writeln!(body, ".grid {{ width: calc({all}ch + {}px); }}", (cols + 1) * 25);
    let _ = writeln!(body, ".grid col:first-child {{ width: calc({}ch + 25px); }}", number_width + 1);
    for (c, (w, n)) in widths.iter().zip(&numeric).enumerate() {
        let _ = writeln!(body, ".grid col:nth-child({}) {{ width: calc({}ch + 25px); }}", c + 2, w + 1);
        if *n {
            let _ = writeln!(body, ".grid td:nth-child({0}), .grid th:nth-child({0}) {{ text-align: right; font-variant-numeric: tabular-nums; }}", c + 2);
        }
    }
    body.push_str("</style>\n");
    let mut colgroup = String::from("<colgroup><col>");
    for _ in 0..cols {
        colgroup.push_str("<col>");
    }
    colgroup.push_str("</colgroup>");
    let _ = write!(body, "<div class=\"sheet\">\n<div class=\"hd\"><table class=\"grid\">{colgroup}<thead><tr><th></th>");
    for c in 0..cols {
        cell(&mut body, "th", table.header.get(c).map_or("", String::as_str));
    }
    body.push_str("</tr></thead></table></div>\n");
    // The height of a row of `lines` lines, in CSS px: its text, padding
    // and border; for chunks not laid out yet.
    let line_h = f64::from(if look.mono_size.is_finite() && look.mono_size > 0.0 { look.mono_size.min(200.0) } else { 13.0 }) * 1.5;
    for (k, chunk) in table.rows.chunks(CHUNK_ROWS).enumerate() {
        let height: f64 = chunk
            .iter()
            .map(|row| {
                let lines = row.iter().map(|t| t.chars().take(MAX_CELL_CHARS).filter(|&c| c == '\n').count() + 1).max().unwrap_or(1);
                lines as f64 * line_h + 7.0
            })
            .sum();
        let _ = writeln!(body, "<div class=\"ch\" style=\"contain-intrinsic-size: auto {}px\"><table class=\"grid\">{colgroup}<tbody>", height.ceil());
        for (i, row) in chunk.iter().enumerate() {
            let _ = write!(body, "<tr><td>{}</td>", k * CHUNK_ROWS + i + 1);
            for c in 0..cols {
                cell(&mut body, "td", row.get(c).map_or("", String::as_str));
            }
            body.push_str("</tr>\n");
        }
        body.push_str("</tbody></table></div>\n");
    }
    body.push_str("</div>\n");
    if let Some(foot) = csv_footer(
        table.rows.len(),
        table.total_rows,
        cols,
        table.total_cols,
        table.text_cut,
    ) {
        let _ = writeln!(body, "<p class=\"foot\">{}</p>", escape(&foot));
    }
    document(title, "csv", look, &body)
}

/// One table cell, up to `MAX_CELL_CHARS` of its text; long text also goes
/// in its tooltip, as the cell may cut it.
fn cell(out: &mut String, tag: &str, text: &str) {
    let _ = write!(out, "<{tag}");
    let cut = text.char_indices().nth(MAX_CELL_CHARS).map(|(at, _)| at);
    if cut.is_some() || text.contains('\n') || text.chars().nth(48).is_some() {
        out.push_str(" title=\"");
        escape_into(out, text);
        out.push('"');
    }
    out.push('>');
    match cut {
        Some(at) => {
            escape_into(out, &text[..at]);
            out.push('…');
        }
        None => escape_into(out, text),
    }
    let _ = write!(out, "</{tag}>");
}

/// The CSV delimiter of a .csv sample: comma, semicolon or tab, whichever splits the first lines (outside quotes) most consistently into more than one field; comma when unsure.
pub fn sniff_delimiter(sample: &[u8]) -> u8 {
    const CANDIDATES: [u8; 3] = *b",;\t";
    const LINES: usize = 50;
    // Fields per line for each candidate.
    let mut counts: Vec<[usize; 3]> = Vec::new();
    let mut line = [1usize; 3];
    let mut quoted = false;
    let mut blank = true;
    let mut complete = false;
    for &b in sample {
        complete = false;
        match b {
            b'"' => {
                quoted = !quoted;
                blank = false;
            }
            b'\n' if !quoted => {
                if !blank {
                    counts.push(line);
                    if counts.len() == LINES {
                        complete = true;
                        break;
                    }
                }
                line = [1; 3];
                blank = true;
                complete = true;
            }
            b'\r' => {}
            _ if !quoted => {
                if let Some(i) = CANDIDATES.iter().position(|&d| d == b) {
                    line[i] += 1;
                }
                blank = false;
            }
            _ => blank = false,
        }
    }
    // The last line counts unless the sample cut it short.
    if !complete && !blank && (counts.is_empty() || sample.len() < SNIFF_BYTES) {
        counts.push(line);
    }
    if counts.is_empty() {
        return b',';
    }
    let mut best: Option<(usize, usize, usize)> = None; // (lines agreeing, fields, candidate)
    for i in 0..CANDIDATES.len() {
        let mut tally: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for c in &counts {
            *tally.entry(c[i]).or_insert(0) += 1;
        }
        let (fields, agree) = tally
            .into_iter()
            .max_by_key(|&(fields, n)| (n, fields))
            .unwrap_or((1, 0));
        if fields < 2 {
            continue;
        }
        if best.is_none_or(|(a, f, _)| (agree, fields) > (a, f)) {
            best = Some((agree, fields, i));
        }
    }
    best.map_or(b',', |(_, _, i)| CANDIDATES[i])
}

/// `n` with thousands separators: 81,220.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n), if n == 1 { one } else { many })
}

/// The footer saying what was left out, e.g. "Showing the first 5,000 of 81,220 rows", with "and the first 200 of 340 columns" and/or a note that text was cut at 2 MB when those apply; None when everything is shown.
pub fn csv_footer(
    rows_shown: usize,
    rows: usize,
    cols_shown: usize,
    cols: usize,
    text_cut: bool,
) -> Option<String> {
    let mut parts = Vec::new();
    if rows_shown < rows {
        parts.push(format!(
            "the first {} of {}",
            grouped(rows_shown),
            plural(rows, "row", "rows")
        ));
    }
    if cols_shown < cols {
        parts.push(format!(
            "the first {} of {}",
            grouped(cols_shown),
            plural(cols, "column", "columns")
        ));
    }
    let cut = format!("cell text was cut at {}", format_size(MAX_CELL_TEXT as u64));
    match (parts.is_empty(), text_cut) {
        (true, false) => None,
        (true, true) => {
            let mut s = cut;
            s[..1].make_ascii_uppercase();
            Some(s)
        }
        (false, _) => {
            let mut s = format!("Showing {}", parts.join(" and "));
            if text_cut {
                let _ = write!(s, "; {cut}");
            }
            Some(s)
        }
    }
}
