//! Where things are: rectangles, and the way from a pixel of an image that
//! was sent back to the page.
//!
//! There are four spaces, each a plain scaling and shift of the next:
//!
//! 1. the image sent: a crop, possibly scaled down;
//! 2. the frame: device pixels of the captured viewport;
//! 3. the viewport: CSS pixels from its top left corner, which is what mouse
//!    events take;
//! 4. the document: CSS pixels from the top of the page, scrolling included.
//!
//! Points are continuous: (0, 0) is the corner of the first pixel, not its
//! middle. [`ViewMap::click`] answers for whole pixels.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect<T> {
    pub x: T,
    pub y: T,
    pub width: T,
    pub height: T,
}

impl<T> Rect<T> {
    pub const fn new(x: T, y: T, width: T, height: T) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
}

impl Rect<u32> {
    /// The first column to the right of it.
    pub fn right(&self) -> u32 {
        self.x + self.width
    }

    /// The first row below it.
    pub fn bottom(&self) -> u32 {
        self.y + self.height
    }

    pub fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, other: &Rect<u32>) -> Rect<u32> {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    pub fn overlaps(&self, other: &Rect<u32>) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn contains(&self, other: &Rect<u32>) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

/// How a frame lay over the page when it was captured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// Frame pixels for each CSS pixel of the viewport, along each axis.
    pub scale: Point,
    /// The document point at the viewport's top left corner.
    pub scroll: Point,
    /// Pinch zoom: viewport pixels for each document pixel. 1 on a desktop.
    pub zoom: f64,
}

impl Default for Geometry {
    fn default() -> Self {
        Geometry {
            scale: Point::new(1.0, 1.0),
            scroll: Point::default(),
            zoom: 1.0,
        }
    }
}

/// From an image that was sent to the page and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewMap {
    /// The part of the frame the image shows, in frame pixels.
    pub part: Rect<u32>,
    /// Size of the image.
    pub width: u32,
    pub height: u32,
    pub geometry: Geometry,
}

impl ViewMap {
    fn shrink(&self) -> Point {
        Point::new(
            self.part.width as f64 / self.width as f64,
            self.part.height as f64 / self.height as f64,
        )
    }

    pub fn image_to_frame(&self, p: Point) -> Point {
        let s = self.shrink();
        Point::new(
            self.part.x as f64 + p.x * s.x,
            self.part.y as f64 + p.y * s.y,
        )
    }

    pub fn frame_to_image(&self, p: Point) -> Point {
        let s = self.shrink();
        Point::new(
            (p.x - self.part.x as f64) / s.x,
            (p.y - self.part.y as f64) / s.y,
        )
    }

    pub fn image_to_viewport(&self, p: Point) -> Point {
        self.geometry.frame_to_viewport(self.image_to_frame(p))
    }

    pub fn viewport_to_image(&self, p: Point) -> Point {
        self.frame_to_image(self.geometry.viewport_to_frame(p))
    }

    pub fn image_to_document(&self, p: Point) -> Point {
        self.geometry
            .viewport_to_document(self.image_to_viewport(p))
    }

    pub fn document_to_image(&self, p: Point) -> Point {
        self.viewport_to_image(self.geometry.document_to_viewport(p))
    }

    /// Where to send a mouse event for pixel (`x`, `y`) of the image: its
    /// middle, in viewport pixels.
    pub fn click(&self, x: u32, y: u32) -> Point {
        self.image_to_viewport(Point::new(x as f64 + 0.5, y as f64 + 0.5))
    }
}

impl Geometry {
    pub fn frame_to_viewport(&self, p: Point) -> Point {
        Point::new(p.x / self.scale.x, p.y / self.scale.y)
    }

    pub fn viewport_to_frame(&self, p: Point) -> Point {
        Point::new(p.x * self.scale.x, p.y * self.scale.y)
    }

    pub fn viewport_to_document(&self, p: Point) -> Point {
        Point::new(
            self.scroll.x + p.x / self.zoom,
            self.scroll.y + p.y / self.zoom,
        )
    }

    pub fn document_to_viewport(&self, p: Point) -> Point {
        Point::new(
            (p.x - self.scroll.x) * self.zoom,
            (p.y - self.scroll.y) * self.zoom,
        )
    }

    /// A frame rectangle in viewport pixels.
    pub fn rect_to_viewport(&self, r: Rect<u32>) -> Rect<f64> {
        Rect::new(
            r.x as f64 / self.scale.x,
            r.y as f64 / self.scale.y,
            r.width as f64 / self.scale.x,
            r.height as f64 / self.scale.y,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) {
        assert!(
            (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6,
            "{a:?} {b:?}"
        );
    }

    fn maps() -> Vec<ViewMap> {
        let mut maps = Vec::new();
        for scale in [1.0, 1.25, 2.0, 3.0] {
            for (width, height) in [(640, 200), (320, 100), (213, 67), (1, 1)] {
                for scroll in [Point::default(), Point::new(12.5, 4321.0)] {
                    for zoom in [1.0, 1.5] {
                        maps.push(ViewMap {
                            part: Rect::new(37, 501, 640, 200),
                            width,
                            height,
                            geometry: Geometry {
                                scale: Point::new(scale, scale),
                                scroll,
                                zoom,
                            },
                        });
                    }
                }
            }
        }
        maps
    }

    #[test]
    fn round_trips_through_every_space() {
        for m in maps() {
            for p in [(0.0, 0.0), (0.5, 0.5), (12.25, 63.0), (1e4, -3.0)] {
                let p = Point::new(p.0, p.1);
                close(m.frame_to_image(m.image_to_frame(p)), p);
                close(m.viewport_to_image(m.image_to_viewport(p)), p);
                close(m.document_to_image(m.image_to_document(p)), p);
            }
        }
    }

    /// The click for a pixel lands inside that pixel, and so do all frame
    /// pixels' own positions when mapped into the image.
    #[test]
    fn whole_pixels_round_trip() {
        for m in maps() {
            for y in 0..m.height {
                for x in 0..m.width {
                    let back = m.viewport_to_image(m.click(x, y));
                    assert_eq!((back.x as u32, back.y as u32), (x, y), "{m:?}");
                }
            }
            let last = m.frame_to_image(Point::new(676.5, 700.5));
            assert!(last.x < m.width as f64 && last.y < m.height as f64);
        }
    }

    #[test]
    fn a_known_place_at_scale_two() {
        // A crop from frame pixel (200, 400), halved, on a page scrolled by
        // 1000 at two device pixels for each CSS pixel.
        let m = ViewMap {
            part: Rect::new(200, 400, 300, 100),
            width: 150,
            height: 50,
            geometry: Geometry {
                scale: Point::new(2.0, 2.0),
                scroll: Point::new(0.0, 1000.0),
                zoom: 1.0,
            },
        };
        assert_eq!(m.click(10, 20), Point::new(110.5, 220.5));
        assert_eq!(
            m.image_to_document(Point::new(10.0, 20.0)),
            Point::new(110.0, 1220.0)
        );
        assert_eq!(
            m.geometry.rect_to_viewport(m.part),
            Rect::new(100.0, 200.0, 150.0, 50.0)
        );
    }

    #[test]
    fn rectangles() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(10, 5, 10, 10);
        assert!(!a.overlaps(&b));
        assert_eq!(a.union(&b), Rect::new(0, 0, 20, 15));
        assert!(a.union(&b).contains(&b));
    }
}
