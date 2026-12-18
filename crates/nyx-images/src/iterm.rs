//! Arguments of iTerm2's `OSC 1337 ; File = <args> : <base64>`.

/// A width or height from iTerm2's arguments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    Auto,
    Cells(f32),
    Px(f32),
    Percent(f32),
}

impl Size {
    fn parse(v: &str) -> Self {
        let num = |s: &str| {
            s.trim()
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
        };
        if let Some(px) = v.strip_suffix("px") {
            num(px).map_or(Size::Auto, Size::Px)
        } else if let Some(p) = v.strip_suffix('%') {
            num(p).map_or(Size::Auto, Size::Percent)
        } else {
            num(v).map_or(Size::Auto, Size::Cells)
        }
    }

    /// In pixels, given the cell size and the screen size along this axis.
    pub fn px(self, cell: f32, screen: f32) -> Option<f32> {
        match self {
            Size::Auto => None,
            Size::Cells(n) => Some(n * cell),
            Size::Px(n) => Some(n),
            Size::Percent(p) => Some(screen * p.min(100.0) / 100.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    /// `inline=1`: show the file. Anything else is a download, which is
    /// ignored (and never written anywhere).
    pub inline: bool,
    /// `size=`: the length of the decoded file, when given.
    pub size: Option<usize>,
    pub width: Size,
    pub height: Size,
    pub preserve_aspect: bool,
}

impl Args {
    pub fn parse(args: &[u8]) -> Self {
        let mut out = Args {
            inline: false,
            size: None,
            width: Size::Auto,
            height: Size::Auto,
            preserve_aspect: true,
        };
        let text = String::from_utf8_lossy(args);
        for item in text.split(';') {
            let Some((key, value)) = item.split_once('=') else {
                continue;
            };
            match key.trim() {
                "inline" => out.inline = value.trim() == "1",
                "size" => out.size = value.trim().parse().ok(),
                "width" => out.width = Size::parse(value.trim()),
                "height" => out.height = Size::parse(value.trim()),
                "preserveAspectRatio" => out.preserve_aspect = value.trim() != "0",
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let a =
            Args::parse(b"name=Zm9v;size=12;width=50%;height=10px;preserveAspectRatio=0;inline=1");
        assert!(a.inline && !a.preserve_aspect);
        assert_eq!(a.size, Some(12));
        assert_eq!((a.width, a.height), (Size::Percent(50.0), Size::Px(10.0)));
        let a = Args::parse(b"width=3;height=auto");
        assert!(!a.inline);
        assert_eq!((a.width, a.height), (Size::Cells(3.0), Size::Auto));
        assert_eq!(Args::parse(b"width=-4;height=nanpx").width, Size::Auto);
        assert_eq!(Args::parse(b"width=inf").width, Size::Auto);
        assert_eq!(Size::Percent(400.0).px(10.0, 200.0), Some(200.0));
    }
}
