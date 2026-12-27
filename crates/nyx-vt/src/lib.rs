//! `nyx-vt`: the terminal emulation core of NyX.
//!
//! Bytes from the program go in through [`Terminal::advance`]; the screen
//! state, events ([`Terminal::drain_events`]) and reply bytes
//! ([`Terminal::take_replies`]) come out. There is no I/O here: the host
//! owns the PTY, threads and rendering.
//!
//! ```
//! use nyx_vt::{Config, Terminal};
//!
//! let mut term = Terminal::new(80, 24, Config::default());
//! term.advance(b"\x1b[1;31mhello\x1b[0m world\r\n");
//! let row = term.viewport_row(0);
//! assert_eq!(row.cells()[0].ch, 'h');
//! ```
//!
//! The pieces:
//! - [`parser`]: the escape-sequence state machine;
//! - [`grid`]: rows, scrollback ring and reflow;
//! - [`cell`]: the 16-byte cell and its side data;
//! - [`term`]: terminal state and the public API ([`Terminal`]);
//! - [`selection`], [`links`]: text selection and link detection;
//! - [`marks`]: ranges of text that are found again later;
//! - [`graphics`]: inline-image payload hooks and placements;
//! - [`unicode`]: character widths generated from the UCD.

pub mod base64;
pub mod cell;
pub mod charset;
pub mod color;
pub mod event;
pub mod graphics;
pub mod grid;
pub mod links;
pub mod marks;
pub mod modes;
pub mod parser;
pub mod selection;
pub mod term;
pub mod unicode;

pub use cell::{Cell, CellExtra, Flags, Hyperlink, UnderlineStyle};
pub use color::{Color, ColorKind, DynamicColor, Palette, Rgb};
pub use event::{
    ClipboardKind, EDITOR_VIEW_VAR, Event, PROGRAM_STATUS_MAX, Terminator, USER_VAR_NAME_MAX, USER_VAR_PENDING_MAX, USER_VAR_VALUE_MAX,
};
pub use graphics::{
    DeleteTarget, GraphicsCommand, GraphicsContext, GraphicsHandler, GraphicsProtocol, Placement,
};
pub use grid::{Grid, Row, SemanticMark};
pub use links::Link;
pub use marks::{MarkId, MarkPlace};
pub use parser::{DEFAULT_MAX_STRING, MAX_CLIPBOARD_STRING};
pub use modes::TermMode;
pub use selection::{SelectionKind, SelectionRange, Side};
pub use term::{
    Config, CursorShape, CursorState, Damage, DamagedRows, Point, Quirks, Scroll, Terminal,
};
