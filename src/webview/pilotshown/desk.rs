//! A pane with a real page and Pilot open over it: the view over the page, its
//! mouse and what goes to and fro as in `app::pilot::pages`, without a window
//! of NyX's.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use nyx_sight::Image;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, MessageReceiver, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

use crate::pilot::reply::{Ref, Words};
use crate::pilot::destination::Job;
use crate::pilot::web::{self, Page, Placed, Question, Sees};
use crate::pilot::{Agent, AgentKind, Asked, Dest, Look, Next, Picked, Pilot, Question as Asks, Slot, Source, Target};
use crate::scene::{Prim, Rect};
use crate::ui::pilotbar::{Ghost, Layer, Outline, PilotView, Pointer, tests::on_pages};
use crate::webview::Frame;
use crate::webview::browser::Event;
use crate::webview::pilotover::Over;
use crate::webview::pointshown::Person;

/// The tag of what is asked beside picks; those come after it.
pub const TAG: u64 = 1 << 62;
pub const PANE: u64 = 7;
/// The agent that is given requests is in this one.
const AGENT: u64 = 3;
/// How large the page is, in points, and where it is in the window, whose
/// pixels are two a point.
pub const PAGE: (f64, f64) = (1000.0, 700.0);
pub const AREA: Rect = Rect { x: 40.0, y: 120.0, w: 2000.0, h: 1400.0 };
const SCALE: f32 = 2.0;

/// A CGEvent.
#[repr(C)]
struct Cg {
    _of_the_system: [u8; 0],
}

// SAFETY: only ever behind a pointer, as a CGEventRef.
unsafe impl RefEncode for Cg {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
}

// SAFETY: laid out as CGPoint, two CGFloats.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateScrollWheelEvent2(source: *const c_void, unit: u32, wheels: u32, down: i32, across: i32, third: i32) -> *mut c_void;
    fn CFRelease(object: *const c_void);
}

/// The views of a page that takes events as AppKit sends them.
#[derive(Clone)]
pub struct Stage {
    /// The page's own view, and what it is in.
    pub page: Retained<AnyObject>,
    pub around: Retained<AnyObject>,
    /// What the page's place is counted in.
    pub content: Retained<AnyObject>,
    /// The number of its window, or 0.
    pub window: isize,
}

/// A page that Pilot can be open over.
pub trait Picks: Person {
    fn stage(&mut self) -> Stage;
    fn ask(&mut self, tag: u64, script: &str);
    /// The documents that were there so far.
    fn document(&self) -> u64;
    /// What came for Pilot since.
    fn told(&mut self) -> Vec<Event>;
    fn mouse_away(&mut self, on: bool);
    fn zoom(&mut self, to: f64);
}

/// Buttons, as `NSEventType` has them.
pub const LEFT: [usize; 3] = [1, 6, 2];
pub const RIGHT: [usize; 3] = [3, 7, 4];
pub const OTHER: [usize; 3] = [25, 27, 26];

pub struct Desk<'a> {
    pub rig: &'a mut dyn Picks,
    stage: Stage,
    pub over: Option<Over>,
    pub pilot: Pilot,
    pub sees: Sees,
    asks: Vec<(u64, Question)>,
    pub private: bool,
    pub driver: Option<u64>,
    /// Why nothing was picked, each time.
    pub whys: Vec<&'static str>,
    /// All that the page told for Pilot, as it came.
    pub heard: String,
    /// How many times it did so without being asked.
    pub told: usize,
    drawn: Vec<Prim>,
    now: Instant,
}

impl<'a> Desk<'a> {
    pub fn new(rig: &'a mut dyn Picks) -> Desk<'a> {
        let stage = rig.stage();
        let mut desk = Desk {
            rig,
            stage,
            over: None,
            pilot: Pilot::new(),
            sees: Sees::default(),
            asks: Vec::new(),
            private: false,
            driver: None,
            whys: Vec::new(),
            heard: String::new(),
            told: 0,
            drawn: Vec::new(),
            now: Instant::now(),
        };
        desk.sees.area = Some(AREA);
        desk.open();
        desk
    }

    /// Pilot opens; a click picks.
    pub fn open(&mut self) {
        let over = Over::new(&self.stage.page, PANE).expect("a view over the page");
        over.place(&self.stage.content, Some(Frame { x: 0.0, y: 0.0, w: PAGE.0, h: PAGE.1 }));
        over.picks(true);
        self.over = Some(over);
        self.rig.mouse_away(true);
    }

    /// The draft is with an agent, or changed again: a click picks no more, or
    /// does.
    pub fn picks(&mut self, on: bool) {
        self.over.as_ref().unwrap().picks(on);
        self.rig.mouse_away(on);
        if !on {
            self.sees.aim(None);
        }
    }

    pub fn close(&mut self) {
        self.over = None;
        self.rig.mouse_away(false);
        self.pilot = Pilot::new();
        self.sees.aim(None);
        self.settle();
    }

    fn page(&self) -> Page<'_> {
        Page { pane: PANE, document: self.rig.document(), private: self.private, driver: self.driver, sees: &self.sees }
    }

    // ----- what the app does -------------------------------------------------

    fn event(&mut self, event: Event) {
        let at = |(x, y): (f64, f64)| (AREA.x + x as f32 * SCALE, AREA.y + y as f32 * SCALE);
        match event {
            Event::PilotMoved { at: to, .. } => {
                let aim = to.and_then(|to| self.page().point(at(to)));
                self.sees.aim(aim);
            }
            Event::PilotPressed { at: to, .. } => {
                let page = Page { pane: PANE, document: self.rig.document(), private: self.private, driver: self.driver, sees: &self.sees };
                match web::pick(&mut self.pilot, page, at(to)) {
                    Picked::Waits(Some(Asked { ticket, what: Asks::Web(question) })) => {
                        self.rig.ask(TAG + ticket, &question.script());
                        self.asks.push((ticket, question));
                    }
                    other => panic!("{other:?}"),
                }
            }
            Event::PilotSees { seen, .. } => {
                self.told += 1;
                self.heard.push_str(&format!("{seen:?}\n"));
                self.sees.hear(self.rig.document(), seen);
            }
            Event::Evaluated { tag: TAG, result, .. } => {
                self.heard.push_str(&format!("{result:?}\n"));
                self.sees.answered(self.rig.document(), &result);
            }
            Event::Evaluated { tag, result, .. } => {
                self.heard.push_str(&format!("{result:?}\n"));
                let Some(i) = self.asks.iter().position(|(ticket, _)| TAG + ticket == tag) else { return };
                let (ticket, question) = self.asks.remove(i);
                let came = question.answer(result, &mut self.sees, self.rig.document(), self.driver);
                self.whys.extend(came.as_ref().err());
                self.pilot.arrive(ticket, came.ok().flatten().map(|target| *target));
            }
            other => panic!("{other:?}"),
        }
    }

    /// Lets things happen for a moment.
    pub fn pass(&mut self, ms: u64) {
        let by = Instant::now() + Duration::from_millis(ms);
        loop {
            self.rig.rest(Duration::from_millis(5));
            for event in self.rig.told() {
                self.event(event);
            }
            let wanted: Vec<u64> = self.pilot.pins_in(PANE).collect();
            let wanted = self.asks.is_empty().then_some(&wanted[..]);
            if let Some(script) = self.sees.due(self.rig.document(), wanted, Instant::now()) {
                self.rig.ask(TAG, &script);
            }
            self.draw();
            if Instant::now() >= by {
                return;
            }
        }
    }

    /// Until all that is asked is answered, and what moved is followed.
    pub fn settle(&mut self) {
        self.pass(300);
        self.until("the page answers", |desk| desk.asks.is_empty());
        self.pass(50);
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Desk) -> bool) {
        let by = Instant::now() + Duration::from_secs(8);
        while !done(self) {
            assert!(Instant::now() < by, "{what}: {:?}", self.sees);
            self.pass(10);
        }
    }

    pub fn view(&self) -> PilotView {
        self.view_at(Instant::now())
    }

    /// As `App::pilot_view` puts it together.
    pub fn view_at(&self, now: Instant) -> PilotView {
        let outline = |slot, (rows, pane): Placed| Outline { slot, rows, pane, on: Layer::Page(PANE) };
        let mut view = PilotView::default();
        for slot in Slot::ALL {
            if let Some(Look::Shown(placed)) = self.pilot.target(slot).map(|_| self.look(slot)) {
                view.outlines.push(outline(Some(slot), placed));
            }
        }
        view.over = self.under().map(|placed| outline(None, placed));
        if let Some(reply) = self.pilot.reply() {
            for (slot, words) in reply.marks() {
                if let Some(at) = view.outlines.iter().find(|o| o.slot == Some(slot)) {
                    view.ghosts.push(Ghost { slot, kind: AgentKind::Claude, words: words.into(), rows: at.rows.clone(), pane: at.pane, on: at.on });
                }
            }
            view.pointer = reply.pointer(now).map(|(at, from)| Pointer { at, from });
        }
        view
    }

    fn draw(&mut self) {
        let Some(over) = &self.over else { return };
        let mut pages = on_pages(&self.view(), SCALE);
        self.drawn = pages.pop().map(|(_, prims)| prims).unwrap_or_default();
        over.show(&self.drawn, (AREA.x, AREA.y), SCALE);
    }

    /// What a click would pick now.
    pub fn under(&self) -> Option<Placed> {
        let aim = self.sees_at()?;
        web::over(&self.pilot, self.page(), aim)
    }

    fn sees_at(&self) -> Option<(f32, f32)> {
        self.sees.aimed().map(|(x, y)| (AREA.x + x * AREA.w, AREA.y + y * AREA.h))
    }

    pub fn look(&self, slot: Slot) -> Look<Placed> {
        let Some(Target { source: Source::Web(anchor), .. }) = self.pilot.target(slot) else { panic!("no element in {slot:?}") };
        web::look(Some(self.page()), anchor)
    }

    // ----- the mouse ---------------------------------------------------------

    fn mouse(&self, kind: usize, (x, y): (f64, f64)) -> (Retained<AnyObject>, Point) {
        // SAFETY: AppKit's messages with the types it declares; the page is as
        // large as its frame, at the top left of what is around it.
        unsafe {
            let frame: Frame = msg_send![&self.stage.page, frame];
            let at = Point { x: frame.x + x, y: frame.y + frame.h - y };
            let event: Retained<AnyObject> = msg_send_id![
                class!(NSEvent),
                mouseEventWithType: kind,
                location: at,
                modifierFlags: 0usize,
                timestamp: 0.0f64,
                windowNumber: self.stage.window,
                context: std::ptr::null::<AnyObject>(),
                eventNumber: 0isize,
                clickCount: 1isize,
                pressure: 1.0f32
            ];
            (event, at)
        }
    }

    /// The view that AppKit gives a press at a point of the page.
    fn hit(&self, at: Point) -> Retained<AnyObject> {
        // SAFETY: as in `mouse`.
        let hit: Option<Retained<AnyObject>> = unsafe { msg_send_id![&self.stage.around, hitTest: at] };
        hit.expect("a view")
    }

    /// The pointer goes there. AppKit tells each view that watches it, whatever
    /// is over that.
    pub fn moves(&mut self, x: f64, y: f64) {
        let (event, _) = self.mouse(5, (x, y));
        // SAFETY: as in `mouse`.
        unsafe {
            for view in [Some(&*self.stage.page), self.over.as_ref().map(Over::native)].into_iter().flatten() {
                let areas: Retained<AnyObject> = msg_send_id![view, trackingAreas];
                let count: usize = msg_send![&areas, count];
                for i in 0..count {
                    let area: Retained<AnyObject> = msg_send_id![&areas, objectAtIndex: i];
                    let options: usize = msg_send![&area, options];
                    let owner: Option<Retained<AnyObject>> = msg_send_id![&area, owner];
                    // `NSTrackingMouseMoved`.
                    if let Some(owner) = owner.filter(|_| options & 0x02 != 0) {
                        let _: () = msg_send![&owner, mouseMoved: &*event];
                    }
                }
            }
        }
        self.settle();
    }

    /// A button goes down at `from`, is dragged to `to` and goes up there: all
    /// of it to the view that was under it as it went down.
    pub fn drags(&mut self, buttons: [usize; 3], from: (f64, f64), to: (f64, f64)) {
        let names: [Sel; 3] = match buttons {
            LEFT => [sel!(mouseDown:), sel!(mouseDragged:), sel!(mouseUp:)],
            RIGHT => [sel!(rightMouseDown:), sel!(rightMouseDragged:), sel!(rightMouseUp:)],
            _ => [sel!(otherMouseDown:), sel!(otherMouseDragged:), sel!(otherMouseUp:)],
        };
        let view = self.hit(self.mouse(buttons[0], from).1);
        for (i, at) in [from, to, to].into_iter().enumerate() {
            if i == 1 && from == to {
                continue;
            }
            let (event, _) = self.mouse(buttons[i], at);
            // SAFETY: a view takes a mouse event by each of these names.
            unsafe {
                let _: () = view.send_message(names[i], (&*event,));
            }
            self.pass(60);
        }
        self.settle();
    }

    /// What a press there asks of the page. It is not asked.
    pub fn question(&mut self, x: f64, y: f64) -> Question {
        let page = Page { pane: PANE, document: self.rig.document(), private: self.private, driver: self.driver, sees: &self.sees };
        let at = (AREA.x + x as f32 * SCALE, AREA.y + y as f32 * SCALE);
        let Picked::Waits(Some(Asked { ticket, what: Asks::Web(question) })) = web::pick(&mut self.pilot, page, at) else { panic!("the page is asked") };
        self.pilot.arrive(ticket, None);
        question
    }

    pub fn press(&mut self, x: f64, y: f64) {
        self.drags(LEFT, (x, y), (x, y));
    }

    /// The wheel turns over the page: its view, or what is over that, is told.
    pub fn wheel(&mut self, down: i32) {
        let view = self.hit(self.mouse(1, (500.0, 350.0)).1);
        // SAFETY: a new event of the system's, in points, which is let go of;
        // it is sent to nobody but the view.
        unsafe {
            let made = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, -down, 0, 0);
            let event: Retained<AnyObject> = msg_send_id![class!(NSEvent), eventWithCGEvent: made.cast::<Cg>()];
            let _: () = msg_send![&view, scrollWheel: &*event];
            CFRelease(made);
        }
    }

    // ----- the page ------------------------------------------------------------

    pub fn js(&mut self, script: &str) -> String {
        self.rig.js(&format!("String({script})")).unwrap()
    }

    /// Where the element that CSS calls `name` is in the page's view, in
    /// points: `zoom` is the page's.
    pub fn at(&mut self, name: &str, zoom: f64) -> [f64; 4] {
        let said = self.js(&format!("(() => {{ const b = document.querySelector({name:?}).getBoundingClientRect(); return [b.left, b.top, b.width, b.height].join(); }})()"));
        let all: Vec<f64> = said.split(',').map(|n| n.parse::<f64>().unwrap() * zoom).collect();
        all.try_into().unwrap()
    }

    /// The middle of it.
    pub fn middle(&mut self, name: &str) -> (f64, f64) {
        let [x, y, w, h] = self.at(name, 1.0);
        (x + w / 2.0, y + h / 2.0)
    }

    /// Points at it and presses there; the target that is there then.
    pub fn pick(&mut self, name: &str) -> Target {
        let (x, y) = self.middle(name);
        self.pick_at(name, x, y)
    }

    pub fn pick_at(&mut self, name: &str, x: f64, y: f64) -> Target {
        let had = self.pilot.targets().count();
        self.moves(x, y);
        self.press(x, y);
        let all: Vec<&Target> = self.pilot.targets().map(|(_, target)| target).collect();
        assert_eq!(all.len(), had + 1, "{name}: {:?} {}", self.whys, self.heard);
        all[had].clone()
    }

    /// Why nothing is picked there.
    pub fn refused(&mut self, x: f64, y: f64) -> &'static str {
        let (had, before) = (self.whys.len(), self.pilot.targets().count());
        self.moves(x, y);
        assert_eq!(self.under(), None);
        self.press(x, y);
        assert_eq!((self.whys.len(), self.pilot.targets().count()), (had + 1, before));
        self.whys[had]
    }

    // ----- where it is ---------------------------------------------------------

    /// Where the target in `slot` shows, in points of the page's view.
    pub fn shown(&self, slot: Slot) -> Option<[f64; 4]> {
        match self.look(slot) {
            Look::Shown((rows, _)) => Some(points(rows[0])),
            Look::Away => None,
            other => panic!("{slot:?}: {other:?}"),
        }
    }

    pub fn is_gone(&self, slot: Slot) -> bool {
        self.look(slot) == Look::Gone
    }

    /// It is where the element that CSS calls `name` is.
    pub fn is_on(&mut self, slot: Slot, name: &str, zoom: f64) {
        let want = self.at(name, zoom);
        let shown = self.shown(slot).unwrap_or_else(|| panic!("{slot:?} is away"));
        assert!(near(shown, want, 1.0), "{slot:?} is at {shown:?}, and {name} at {want:?}");
    }

    // ----- the agent -------------------------------------------------------------

    /// Gives the draft to an agent: the text, and a reference for each target.
    pub fn give(&mut self) -> (String, Vec<Ref>) {
        let agent = Agent { pane: AGENT, job: Job::stand_in(AgentKind::Claude, 1) };
        self.pilot.agents_are(vec![Dest { agent, label: "Claude".into() }], self.now);
        self.pilot.choose(agent);
        let mut text = String::new();
        for next in [Next::Review, Next::Given] {
            self.now += Duration::from_secs(2);
            let did = self.pilot.next(self.now, true, |_, payload| {
                text = payload.text().into();
                Ok(())
            });
            assert_eq!(did, next);
        }
        self.picks(false);
        let refs = text.split_whitespace().filter_map(Ref::parse).collect();
        (text, refs)
    }

    /// What `nyx pilot point` does in the app once it is known who asks:
    /// false when it is refused.
    pub fn points(&mut self, reference: &Ref, words: &str) -> bool {
        for slot in Slot::ALL {
            if self.pilot.target(slot).is_some() && self.is_gone(slot) {
                self.pilot.reply_mut().unwrap().lose(slot);
            }
        }
        let now = self.now;
        let Some(slot) = self.pilot.reply().unwrap().slot(reference, now) else { return false };
        self.pilot.reply_mut().unwrap().point(slot, Words::parse(words).unwrap(), now, true).unwrap();
        self.pass(50);
        true
    }

    // ----- what is seen ------------------------------------------------------------

    /// What is over the page, two pixels a point.
    pub fn drawing(&self) -> Drawn {
        Drawn(self.over.as_ref().unwrap().picture(PAGE))
    }

    /// The page with what is over it. Kept in the folder that
    /// `NYX_PILOT_PICTURES` names, for someone to look at.
    pub fn keep(&mut self, name: &str) {
        let Some(folder) = std::env::var_os("NYX_PILOT_PICTURES") else { return };
        let mut page = Image::default();
        page.decode(&self.rig.picture().unwrap()).unwrap();
        let Drawn((width, height, over)) = self.drawing();
        // At some zooms the page's picture is a pixel larger.
        let across = page.stride();
        for (under, over) in page.rgb.chunks_exact_mut(across).zip(over.chunks_exact(width * 4)).take(height) {
            for (under, over) in under.as_chunks_mut::<3>().0.iter_mut().zip(over.as_chunks::<4>().0) {
                for i in 0..3 {
                    under[i] = (over[i] as u32 + under[i] as u32 * (255 - over[3] as u32) / 255).min(255) as u8;
                }
            }
        }
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), page.to_png().unwrap()).unwrap();
    }
}

fn points(r: Rect) -> [f64; 4] {
    [r.x - AREA.x, r.y - AREA.y, r.w, r.h].map(|n| f64::from(n / SCALE))
}

pub fn near(a: [f64; 4], b: [f64; 4], by: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

/// Pixels of what is over a page: how wide and high, and red, green, blue and
/// alpha of each.
pub struct Drawn((usize, usize, Vec<u8>));

impl Drawn {
    /// How many pixels in a part of the page, in points, have anything.
    pub fn ink(&self, part: [f64; 4]) -> usize {
        let (width, height, pixels) = &self.0;
        let [x, y, w, h] = part.map(|n| (n * f64::from(SCALE)).round() as isize);
        let inside = |n: isize, most: usize| n.clamp(0, most as isize) as usize;
        let rows = inside(y, *height)..inside(y + h, *height);
        rows.map(|row| (inside(x, *width)..inside(x + w, *width)).filter(|col| pixels[(row * width + col) * 4 + 3] > 30).count()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.ink([0.0, 0.0, PAGE.0, PAGE.1]) == 0
    }

    /// There is a line around `part`: right outside of each of its sides, along
    /// most of that.
    pub fn is_around(&self, [x, y, w, h]: [f64; 4]) -> bool {
        const OUT: f64 = 5.0;
        let long = |part: [f64; 4], along: f64| self.ink(part) as f64 > along * f64::from(SCALE) * 0.8;
        long([x, y - OUT, w, OUT], w) && long([x, y + h, w, OUT], w) && long([x - OUT, y, OUT, h], h) && long([x + w, y, OUT, h], h)
    }
}
