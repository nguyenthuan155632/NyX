//! How much is kept of each text of a conversation. A text that was longer
//! ends with `… (truncated)`; an output that was longer keeps its start and its
//! end, with that line between them.

/// Longest prompt, message, thought and text of a notice, in bytes.
pub const TEXT: usize = 32 * 1024;
/// Longest output of a command in a [`StepDetail`](super::StepDetail), in bytes.
pub const OUTPUT: usize = 16 * 1024;
/// Most lines of a diff.
pub const DIFF_LINES: usize = 2_000;
/// Longest line of a diff, in bytes.
pub const DIFF_LINE: usize = 1024;
/// Most lines, and bytes, of the excerpt of an output.
pub const EXCERPT_LINES: usize = 8;
pub const EXCERPT: usize = 1024;
/// Longest title, in characters.
pub const TITLE: usize = 80;
/// The same of a notice, which is a whole sentence.
pub const NOTICE_TITLE: usize = 200;
/// Longest note and result, in bytes.
pub const NOTE: usize = 1024;
/// Longest line that is read again for its detail, in bytes.
pub const DETAIL_LINE: u64 = 16 * 1024 * 1024;
/// Largest picture that is read, in bytes as it is decoded.
pub const PICTURE: usize = 20 * 1024 * 1024;
/// Most results kept of calls that were not seen yet, for older lines to come.
pub const ORPHANS: usize = 256;
