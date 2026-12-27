//! A Mac that can be looked at, with pictures that a test sets.

use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::mac::{Fake, Folder, Hand, LONG, Mac, times};
use crate::timing::Timing;
use crate::{DeviceId, Event, Host, LookAct, LookOffer, LookTarget, Mime, Notice, Session, Shot, Size, Workspace, feature};

/// The pane for which the made-up host panics.
pub(super) const BROKEN: u64 = 13;

pub(super) fn shot(data: impl Into<Vec<u8>>) -> Shot {
    Shot { mime: Mime::Jpeg, data: data.into(), width: 800, height: 600, taken: 1_800_000_000_123, of: Size { width: 1600, height: 1200 } }
}

pub(super) struct Sights {
    pub usual: Arc<Fake>,
    pub offers: Mutex<Vec<LookOffer>>,
    /// What everything looks like, or why it cannot be seen.
    pub sight: Mutex<Result<Shot, String>>,
    /// Of what a shot was asked for, and with which longest side.
    pub shots: Mutex<Vec<(LookTarget, u32)>>,
    pub acts: Mutex<Vec<(LookTarget, LookAct)>>,
    /// The phone that may do something to the windows and the screens.
    pub lets: Mutex<Option<DeviceId>>,
    /// What a picture is scaled to. Without, it is left to the crate.
    pub scaled: Mutex<Option<Result<Shot, String>>>,
    /// How often a shot was asked for.
    pub looked: AtomicUsize,
    /// Locked by a test that wants the host to hang.
    pub hold: Mutex<()>,
}

impl Sights {
    pub(super) fn looked(&self) -> usize {
        self.looked.load(Ordering::SeqCst)
    }
}

impl Host for Sights {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::LOOK]
    }

    fn look_targets(&self) -> Result<Vec<LookOffer>, String> {
        self.usual.act("targets".into())?;
        Ok(self.offers.lock().unwrap().clone())
    }

    fn look_shot(&self, target: LookTarget, max: u32) -> Result<Shot, String> {
        self.shots.lock().unwrap().push((target, max));
        self.looked.fetch_add(1, Ordering::SeqCst);
        assert_ne!(target, LookTarget::pane(BROKEN), "the test wants it");
        let _hold = self.hold.lock();
        // Never taken at the same time as another.
        self.sight.lock().unwrap().clone().map(|shot| Shot { taken: shot.taken + self.looked() as u64, ..shot })
    }

    fn look_targets_for(&self, phone: DeviceId) -> Result<Vec<LookOffer>, String> {
        let may = *self.lets.lock().unwrap() == Some(phone);
        let mut offers = self.look_targets()?;
        for offer in &mut offers {
            if let LookOffer::Window { acts, .. } | LookOffer::Screen { acts, .. } = offer {
                *acts = may;
            }
        }
        Ok(offers)
    }

    fn look_act_by(&self, phone: DeviceId, target: LookTarget, act: LookAct) -> Result<(), String> {
        if *self.lets.lock().unwrap() != Some(phone) {
            return self.look_act(target, act);
        }
        self.acts.lock().unwrap().push((target, act));
        Ok(())
    }

    fn look_act(&self, target: LookTarget, act: LookAct) -> Result<(), String> {
        self.usual.act("act".into())?;
        if target.kind != crate::LookKind::Pane {
            return Err("a window can only be looked at".into());
        }
        self.acts.lock().unwrap().push((target, act));
        Ok(())
    }

    fn scale(&self, bytes: &[u8], mime: Mime, max: u32) -> Result<Shot, String> {
        self.usual.act(format!("scale {} bytes to {max}", bytes.len()))?;
        // The usual host has none of its own.
        self.scaled.lock().unwrap().clone().unwrap_or_else(|| self.usual.scale(bytes, mime, max))
    }

    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

/// A [`Mac`] whose host is one of these.
pub(super) struct Gallery {
    mac: Mac,
    pub sights: Arc<Sights>,
}

impl Deref for Gallery {
    type Target = Mac;

    fn deref(&self) -> &Mac {
        &self.mac
    }
}

impl Gallery {
    pub(super) fn new() -> Self {
        Self::with(times())
    }

    pub(super) fn with(timing: Timing) -> Self {
        let mut made = None;
        let clock = Arc::new(Hand::new());
        let timing = Timing { clock: clock.clone(), ..timing };
        let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
            let sights = Arc::new(Sights {
                usual,
                offers: Mutex::default(),
                sight: Mutex::new(Ok(shot("one"))),
                shots: Mutex::default(),
                acts: Mutex::default(),
                lets: Mutex::default(),
                scaled: Mutex::default(),
                looked: AtomicUsize::new(0),
                hold: Mutex::default(),
            });
            made = Some(sights.clone());
            sights
        });
        Self { mac, sights: made.unwrap() }
    }

    pub(super) fn becomes(&self, sight: Result<Shot, String>) {
        *self.sights.sight.lock().unwrap() = sight;
    }
}

/// What `session` is shown next, and of what.
pub(super) fn seen(session: &Session) -> (LookTarget, Result<Vec<u8>, String>) {
    match session.next_event(LONG) {
        Some(Event::Look { target, shot }) => (target, Ok(shot.data)),
        Some(Event::LookFailed { target, error }) => (target, Err(error)),
        other => panic!("no picture but {other:?}"),
    }
}
