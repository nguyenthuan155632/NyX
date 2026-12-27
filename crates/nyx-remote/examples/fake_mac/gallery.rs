//! The pictures in the terminals: simple ones that are drawn here, each in a box of
//! cells that moves with the text, as an agent shows those that it read.

use nyx_remote::{Mime, Picture, Size, TermClip, TermLeftOut, TermPicture};

use crate::sights;

/// How large the first ones are, and the cells that each gets.
const SHAPES: [(Size, u32, u32); 3] = [
    (Size { width: 960, height: 640 }, 24, 8),
    (Size { width: 400, height: 640 }, 10, 8),
    (Size { width: 320, height: 320 }, 6, 3),
];

/// One that was printed.
struct Shown {
    number: u32,
    /// The number of the first line of its box, and its column.
    line: u64,
    col: u32,
}

#[derive(Default)]
pub struct Gallery {
    shown: Vec<Shown>,
    /// How many there were ever. No number is given twice.
    count: u32,
}

fn shape(number: u32) -> (Size, u32, u32) {
    SHAPES[(number as usize).min(SHAPES.len()) - 1]
}

impl Gallery {
    /// The next picture is at this place. How many columns and rows it has.
    pub fn put(&mut self, line: u64, col: u32, small: bool) -> (u32, u32) {
        self.count = if small { self.count.max(2) } else { self.count } + 1;
        self.shown.push(Shown { number: self.count, line, col });
        let (_, cols, rows) = shape(self.count);
        (cols, rows)
    }

    /// Whether the next two are the wide one and the tall one.
    pub fn is_new(&self) -> bool {
        self.count == 0
    }

    /// Nothing before line `oldest` is kept.
    pub fn forget(&mut self, oldest: u64) {
        self.shown.retain(|one| one.line + u64::from(shape(one.number).2) > oldest);
    }

    /// Those in the `rows` lines from `first` on.
    pub fn within(&self, first: u64, rows: u32) -> (Vec<TermPicture>, Option<TermLeftOut>) {
        let all = self.shown.iter().filter_map(|one| {
            let (size, cols, high) = shape(one.number);
            let row = i32::try_from(one.line as i64 - first as i64).ok()?;
            let seen = row < rows as i32 && row + high as i32 > 0;
            // The third is partly under something else.
            let clip = (one.number == 3).then_some(TermClip { row, col: one.col as i32, rows: high, cols: cols - 2 });
            let picture = TermPicture { id: format!("fake-{}", one.number), row, col: one.col as i32, rows: high, cols, width: size.width, height: size.height, clip, ..TermPicture::default() };
            seen.then_some(picture)
        });
        let mut all = all.collect();
        let left_out = TermLeftOut::cut(&mut all, rows, |one| one);
        (all, left_out)
    }

    pub fn picture(&self, id: &str, max: u32) -> Result<Picture, String> {
        let number = id.strip_prefix("fake-").and_then(|number| number.parse().ok());
        let one = self.shown.iter().find(|one| Some(one.number) == number).ok_or("this picture is not in the terminal any more")?;
        let (width, height, data) = sights::sample(shape(one.number).0, one.number, max);
        Ok(Picture { mime: Mime::Png, data, width, height })
    }
}

#[cfg(test)]
mod tests {
    use nyx_remote::{TermInput, TermKey};

    use crate::shell::Shell;

    fn typed(shell: &mut Shell, text: &str) {
        shell.input(TermInput::Type(text.into()));
        shell.input(TermInput::Key { key: TermKey::Enter, ctrl: false, alt: false, shift: false });
    }

    #[test]
    fn two_pictures_go_up_with_the_text_and_are_in_the_history_then() {
        let mut shell = Shell::with_pictures("web");
        let screen = shell.screen();
        let places: Vec<_> = screen.pictures.iter().map(|one| (one.row, one.col, one.rows, one.cols)).collect();
        assert_eq!((places.len(), places[1].1 - places[0].1), (2, 26));
        let got = shell.picture(&screen.pictures[0].id, 480).unwrap();
        assert_eq!((got.width, got.height), (480, 320));

        typed(&mut shell, "seq 100");
        let after = shell.screen();
        assert!(after.pictures.is_empty());
        let history = shell.history(after.top, 1000);
        let line = |first: u64, row: i32| first + row as u64;
        assert_eq!(line(history.first, history.pictures[0].row), line(screen.top, screen.pictures[0].row));

        typed(&mut shell, "pictures");
        assert!(shell.screen().pictures[0].clip.is_some());
        typed(&mut shell, "thumbs 150");
        let many = shell.history(shell.screen().top + 1000, 1000);
        assert!(many.pictures_left_out.is_some() || shell.screen().pictures_left_out.is_some());
        typed(&mut shell, "clear");
        assert!(shell.screen().pictures.is_empty() && shell.picture("fake-1", 100).is_err());
    }
}
