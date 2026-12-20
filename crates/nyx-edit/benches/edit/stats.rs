//! Medians, percentiles and plain-text tables.

use std::time::Duration;

pub struct Summary {
    sorted: Vec<Duration>,
}

pub fn summary(xs: &[Duration]) -> Summary {
    let mut sorted = xs.to_vec();
    sorted.sort();
    Summary { sorted }
}

fn ms(d: Duration) -> String {
    let ms = d.as_secs_f64() * 1e3;
    if ms >= 100.0 {
        format!("{ms:.0} ms")
    } else if ms >= 1.0 {
        format!("{ms:.2} ms")
    } else {
        format!("{:.1} µs", ms * 1e3)
    }
}

impl Summary {
    /// The value at quantile `q` (nearest rank).
    pub fn q(&self, q: f64) -> Duration {
        if self.sorted.is_empty() {
            return Duration::ZERO;
        }
        let i = ((q * self.sorted.len() as f64).ceil() as usize).clamp(1, self.sorted.len()) - 1;
        self.sorted[i]
    }
    pub fn median_ms(&self) -> f64 {
        self.q(0.5).as_secs_f64() * 1e3
    }
    pub fn median(&self) -> String {
        ms(self.q(0.5))
    }
    pub fn p99(&self) -> String {
        ms(self.q(0.99))
    }
    pub fn max(&self) -> String {
        ms(self.q(1.0))
    }
}

pub fn fmt_ms(d: Duration) -> String {
    ms(d)
}

pub fn fmt_bytes(n: usize) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 10 << 10 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

/// A Markdown table, printed as it is filled so partial runs show.
pub struct Table {
    head: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new(title: &str, head: &[&str]) -> Table {
        println!("\n### {title}\n");
        println!("| {} |", head.join(" | "));
        println!("|{}", "---|".repeat(head.len()));
        Table { head: head.iter().map(|s| s.to_string()).collect(), rows: Vec::new() }
    }
    pub fn row(&mut self, row: Vec<String>) {
        debug_assert_eq!(row.len(), self.head.len());
        println!("| {} |", row.join(" | "));
        self.rows.push(row);
    }
    pub fn print(&self) {}
}
