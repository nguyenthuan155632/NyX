use super::*;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGDataProviderCreateWithCFData(data: *const c_void) -> *const c_void;
    #[allow(clippy::too_many_arguments)]
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits: usize,
        pixel: usize,
        across: usize,
        space: *mut c_void,
        info: u32,
        provider: *mut c_void,
        decode: *const f64,
        smooth: bool,
        intent: i32,
    ) -> *mut c_void;
}

/// An NSImage of `dots`, two of them to a point, made as WebKit makes one:
/// with rows that are longer than what is in them.
fn drawn(dots: &[[u8; 3]], width: usize) -> Retained<AnyObject> {
    let (height, across) = (dots.len() / width, width * 4 + 64);
    let row = |row: &[[u8; 3]]| row.iter().flat_map(|[r, g, b]| [*b, *g, *r, 255]).chain([0; 64]).collect::<Vec<u8>>();
    let bytes = dots.chunks(width).flat_map(row).collect::<Vec<u8>>();
    let at = |object: &Retained<AnyObject>| Retained::as_ptr(object).cast_mut().cast::<c_void>();
    // SAFETY: CoreGraphics' and AppKit's calls with the types they declare. What
    // is created is this function's to release, and the data is as long as the
    // rows that are told.
    unsafe {
        let space = Retained::from_raw(CGColorSpaceCreateWithName(kCGColorSpaceSRGB).cast()).unwrap();
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
        let provider = Retained::from_raw(CGDataProviderCreateWithCFData(at(&data)).cast_mut().cast()).unwrap();
        // Little endian, alpha first and multiplied by.
        let info = 2 << 12 | 2;
        let image = Retained::from_raw(CGImageCreate(width, height, 8, 32, across, at(&space), info, at(&provider), std::ptr::null(), false, 0).cast()).unwrap();
        let size = Size { w: width as f64 / 2.0, h: height as f64 / 2.0 };
        let alloc: Allocated<AnyObject> = msg_send_id![class!(NSImage), alloc];
        msg_send_id![alloc, initWithCGImage: CgImage(at(&image)), size: size]
    }
}

fn read(png: &[u8]) -> Image {
    let mut image = Image::default();
    image.decode(png).unwrap();
    image
}

#[test]
fn a_snapshot_and_its_file_have_the_same_dots_on_any_thread() {
    // Every level of each colour, and no two next to each other alike.
    let dots: Vec<[u8; 3]> = (0..64 * 48u32).map(|n| [n as u8, (n * 7) as u8, (n >> 4) as u8]).collect();
    let image = drawn(&dots, 64);
    // SAFETY: an NSImage.
    let snapshot = unsafe { Snapshot::of(&image) }.unwrap();
    assert!(snapshot.pixels().is_some());
    // As NyX made the file before, of the image itself.
    // SAFETY: AppKit's messages with the types it declares.
    let whole = unsafe {
        let tiff: Retained<AnyObject> = msg_send_id![&image, TIFFRepresentation];
        let rep: Retained<AnyObject> = msg_send_id![class!(NSBitmapImageRep), imageRepWithData: &*tiff];
        let none: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionary];
        let data: Retained<AnyObject> = msg_send_id![&rep, representationUsingType: PNG, properties: &*none];
        data_bytes(&data).unwrap()
    };
    // It outlives the image it is of.
    drop(image);
    let taken = Taken::Snapshot(snapshot);
    let (pixels, file) = std::thread::spawn(move || (taken.image().unwrap(), taken.file().unwrap())).join().unwrap();
    assert_eq!((pixels.width, pixels.height), (64, 48));
    assert_eq!(pixels.rgb, dots.concat());
    assert!(read(&file) == pixels);
    assert!(*file == whole, "{} bytes, not {}", file.len(), whole.len());
    // 5,669 dots to a metre are 144 to an inch: two to a point.
    let at = file.windows(4).position(|w| w == b"pHYs").unwrap() + 4;
    assert_eq!(file[at..at + 9], [0, 0, 0x16, 0x25, 0, 0, 0x16, 0x25, 1]);
    assert!([b"iCCP", b"sRGB"].iter().any(|name| file.windows(4).any(|w| w == *name)));
}

#[test]
fn a_picture_of_another_kind_than_webkits_is_read_from_its_file() {
    let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x01D\x00;";
    // SAFETY: AppKit's messages, with the types they declare; drawing
    // nothing, the bitmap needs no window.
    let snapshot = unsafe {
        let alloc: Allocated<AnyObject> = msg_send_id![class!(NSImage), alloc];
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: gif.as_ptr().cast::<c_void>(), length: gif.len()];
        let image: Retained<AnyObject> = msg_send_id![alloc, initWithData: &*data];
        Snapshot::of(&image).unwrap()
    };
    assert!(snapshot.pixels().is_none());
    let taken = Taken::Snapshot(snapshot);
    assert!(taken.file().unwrap().starts_with(b"\x89PNG\r\n"));
    let image = taken.image().unwrap();
    assert_eq!((image.width, image.height), (1, 1));
}
