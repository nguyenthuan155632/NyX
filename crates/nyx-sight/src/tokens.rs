//! About how many tokens an image costs a vision model.
//!
//! Estimates from each provider's published rules, looked up in December
//! 2026. What is billed can differ, and the rules change. A model of another
//! provider needs one more implementation of [`ImageTokens`].

/// Estimates the tokens for one image of the given size in pixels.
pub trait ImageTokens {
    /// The provider and the kind of model.
    fn name(&self) -> &str;
    fn estimate(&self, width: u32, height: u32) -> u64;
}

/// Anthropic: one token for each 28x28 patch, after the image was reduced to
/// fit a longest side and a number of patches.
///
/// <https://platform.claude.com/docs/en/build-with-claude/vision> and
/// <https://platform.claude.com/docs/en/build-with-claude/vision-coordinates>
#[derive(Debug, Clone, Copy)]
pub struct Anthropic {
    name: &'static str,
    edge: u32,
    tokens: u64,
}

impl Anthropic {
    /// Models from version 4.7 on.
    pub const HIGH_RESOLUTION: Anthropic = Anthropic {
        name: "Anthropic, high resolution",
        edge: 2576,
        tokens: 4784,
    };
    /// All others.
    pub const STANDARD: Anthropic = Anthropic {
        name: "Anthropic, standard",
        edge: 1568,
        tokens: 1568,
    };

    fn fits(&self, width: u32, height: u32) -> bool {
        let (w, h) = (width.div_ceil(28), height.div_ceil(28));
        w * 28 <= self.edge && h * 28 <= self.edge && w as u64 * h as u64 <= self.tokens
    }

    /// The size the provider reduces an image to, by the search given in its
    /// documentation.
    pub fn resized(&self, width: u32, height: u32) -> (u32, u32) {
        if self.fits(width, height) {
            return (width, height);
        }
        if height > width {
            let (h, w) = self.resized(height, width);
            return (w, h);
        }
        let ratio = width as f64 / height as f64;
        let other = |w: u32| ((w as f64 / ratio).round_ties_even() as u32).max(1);
        let (mut low, mut high) = (1, width);
        while low + 1 < high {
            let middle = (low + high) / 2;
            if self.fits(middle, other(middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        (low, other(low))
    }
}

impl ImageTokens for Anthropic {
    fn name(&self) -> &str {
        self.name
    }

    fn estimate(&self, width: u32, height: u32) -> u64 {
        let (w, h) = self.resized(width, height);
        w.div_ceil(28) as u64 * h.div_ceil(28) as u64
    }
}

/// OpenAI's newer models: 32x32 patches times a factor, after the image was
/// reduced to fit a longest side and a number of patches.
///
/// <https://developers.openai.com/api/docs/guides/images-vision>, "Patch-based
/// image tokenization"
#[derive(Debug, Clone, Copy)]
pub struct OpenAiPatches {
    name: &'static str,
    edge: u32,
    patches: u32,
    factor: f64,
}

impl OpenAiPatches {
    /// `gpt-5.4`, `gpt-5.5` and the `gpt-5.6` family with `detail: high`.
    pub const HIGH: OpenAiPatches = OpenAiPatches {
        name: "OpenAI gpt-5.4 to 5.6, high detail",
        edge: 2048,
        patches: 2500,
        factor: 1.2,
    };
}

impl ImageTokens for OpenAiPatches {
    fn name(&self) -> &str {
        self.name
    }

    fn estimate(&self, width: u32, height: u32) -> u64 {
        let fit = (self.edge as f64 / width.max(height) as f64).min(1.0);
        let mut w = (width as f64 * fit).round().max(1.0);
        let mut h = (height as f64 * fit).round().max(1.0);
        let count = |w: f64, h: f64| (w / 32.0).ceil() * (h / 32.0).ceil();
        if count(w, h) > self.patches as f64 {
            let shrink = (1024.0 * self.patches as f64 / (w * h)).sqrt();
            let whole = |side: f64| (side * shrink / 32.0).floor() / (side * shrink / 32.0);
            let shrink = shrink * whole(w).min(whole(h));
            // A hair more than nothing, so that a side of exactly 1600 is not
            // rounded down to 1599.
            w = (w * shrink + 1e-6).floor().max(1.0);
            h = (h * shrink + 1e-6).floor().max(1.0);
        }
        (count(w, h) * self.factor).ceil() as u64
    }
}

/// OpenAI's `gpt-4o` and `gpt-4.1` with `detail: high`: a base and an amount
/// for each 512x512 tile, after the image was reduced to 2048 on the long
/// side and 768 on the short one.
///
/// <https://developers.openai.com/api/docs/guides/images-vision>, "Tile-based
/// image tokenization"
#[derive(Debug, Clone, Copy)]
pub struct OpenAiTiles;

impl ImageTokens for OpenAiTiles {
    fn name(&self) -> &str {
        "OpenAI gpt-4o and 4.1, high detail"
    }

    fn estimate(&self, width: u32, height: u32) -> u64 {
        let (w, h) = (width as f64, height as f64);
        let fit = (2048.0 / w.max(h)).min(1.0);
        let fit = fit.min(768.0 / w.min(h));
        let tiles = |side: f64| (side * fit / 512.0 - 1e-9).ceil().max(1.0) as u64;
        85 + 170 * tiles(w) * tiles(h)
    }
}

/// Google's Gemini 3 and 4: about the same for every image, whatever its
/// size; set by the `media_resolution` of the request. Small crops save
/// nothing here unless they are sent with a lower setting.
///
/// <https://ai.google.dev/gemini-api/docs/media-resolution>, "Token counts"
#[derive(Debug, Clone, Copy)]
pub enum Gemini {
    Low,
    Medium,
    /// Also what is used when nothing is set.
    High,
    UltraHigh,
}

impl ImageTokens for Gemini {
    fn name(&self) -> &str {
        match self {
            Gemini::Low => "Google Gemini 3 and 4, low",
            Gemini::Medium => "Google Gemini 3 and 4, medium",
            Gemini::High => "Google Gemini 3 and 4, high",
            Gemini::UltraHigh => "Google Gemini 3 and 4, ultra high",
        }
    }

    fn estimate(&self, _width: u32, _height: u32) -> u64 {
        match self {
            Gemini::Low => 280,
            Gemini::Medium => 560,
            Gemini::High => 1120,
            Gemini::UltraHigh => 2240,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table and the worked example in the documentation.
    #[test]
    fn anthropic_examples() {
        let (standard, high) = (Anthropic::STANDARD, Anthropic::HIGH_RESOLUTION);
        for (w, h, small, large) in [
            (200, 200, 64, 64),
            (1000, 1000, 1296, 1296),
            (1092, 1092, 1521, 1521),
            (1920, 1080, 1560, 2691),
            (2000, 1500, 1564, 3888),
            (3840, 2160, 1560, 4784),
        ] {
            assert_eq!(standard.estimate(w, h), small, "{w}x{h}");
            assert_eq!(high.estimate(w, h), large, "{w}x{h}");
        }
        assert_eq!(standard.resized(1920, 1080), (1456, 819));
        assert_eq!(standard.resized(1075, 1520), (924, 1307));
        assert_eq!(high.resized(3840, 2160), (2576, 1449));
    }

    #[test]
    fn openai_patch_examples() {
        // The documentation's examples allow a longer side than this does,
        // which makes no difference to the first two.
        let m = OpenAiPatches::HIGH;
        assert_eq!(m.estimate(1024, 1024), 1229);
        assert_eq!(m.estimate(2048, 2048), 3000);
        let longer = OpenAiPatches { edge: 65_535, ..m };
        assert_eq!(longer.estimate(4096, 512), 2458);
    }

    /// Worked out by hand from the published steps.
    #[test]
    fn openai_tiles() {
        let m = OpenAiTiles;
        assert_eq!(m.estimate(200, 200), 85 + 170);
        // 768x768: four tiles.
        assert_eq!(m.estimate(1024, 1024), 85 + 170 * 4);
        // 1365x768: three by two.
        assert_eq!(m.estimate(1920, 1080), 85 + 170 * 6);
    }
}
