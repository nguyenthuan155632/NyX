//! The QR code of a pairing link, as rows of dark squares.

/// A code, `size` squares wide and high.
#[derive(Debug, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    /// Dark squares beside each other: how far from the left and from the top
    /// they start, and how many they are.
    pub runs: Vec<(usize, usize, usize)>,
}

/// How many squares are left white around a code, for a camera to find it.
pub const QUIET: usize = 4;

impl Qr {
    /// `None` for a text that is too long for one.
    pub fn of(text: &str) -> Option<Self> {
        let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
        let size = code.width();
        let mut runs = Vec::new();
        for (y, row) in code.to_colors().chunks(size).enumerate() {
            let mut x = 0;
            for squares in row.chunk_by(|a, b| a == b) {
                if squares[0] == qrcode::Color::Dark {
                    runs.push((x, y, squares.len()));
                }
                x += squares.len();
            }
        }
        Some(Self { size, runs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_becomes_a_code_with_its_three_corners() {
        let qr = Qr::of("nyx://pair?h=100.101.102.103,192.168.1.20&p=47600&c=ABC234&n=Studio").unwrap();
        assert!(qr.size >= 21 && (qr.size - 17).is_multiple_of(4), "{}", qr.size);
        for corner in [(0, 0, 7), (qr.size - 7, 0, 7), (0, qr.size - 7, 7), (0, qr.size - 1, 7)] {
            assert!(qr.runs.contains(&corner), "{corner:?}");
        }
        assert!(qr.runs.iter().all(|(x, y, n)| x + n <= qr.size && *y < qr.size));
        assert_eq!(Qr::of(&"x".repeat(5_000)), None);
    }
}
