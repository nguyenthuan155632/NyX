//! `nyx edit`: a plain text editor that runs in a terminal, drawn like the
//! rest of NyX.
//!
//! The parts: [`doc`] reads and writes files, [`text`] measures lines,
//! [`editor`] holds the state and acts on events, [`input`] decodes what
//! the terminal sends, [`view`] draws, [`highlight`] and [`lang`] colour
//! the text, [`wrap`] breaks long lines into rows, [`recover`] keeps
//! unsaved changes when the editor is ended, [`pointing`] tells NyX which
//! lines are on screen, [`reviewed`] marks the lines a review is about, and
//! [`tty`] runs it all on a terminal.

pub mod doc;
pub mod editor;
pub mod highlight;
pub mod input;
pub mod lang;
mod mapped;
pub mod pointing;
pub mod recover;
pub mod reviewed;
pub mod text;
pub mod tty;
pub mod view;
pub mod wrap;

pub use editor::{Editor, Options};
pub use tty::run;
