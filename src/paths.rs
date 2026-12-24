//! File paths in terminal output, opened with ⌘-click: finding one under
//! the pointer, with the line and column that compilers, grep, tracebacks
//! and stack frames print with it; resolving it against the pane's
//! directory; and learning whether it exists without holding up the
//! window (a stat on a network volume can take long).

mod blocks;
mod candidates;
mod prober;
mod remote;

pub use blocks::*;
pub use candidates::*;
pub use prober::*;
pub use remote::*;

#[cfg(test)]
mod tests;
