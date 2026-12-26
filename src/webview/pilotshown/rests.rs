//! What following an element costs the page, and that it is still followed
//! whatever moves it.

use super::*;

fn page(r: &Request, _port: u16) -> (String, String) {
    let body = match r.path.as_str() {
        // Something always moves here, and none of that is where the button is.
        "/still" => {
            r#"<style id=sheet>@keyframes turn{to{transform:rotate(1turn)}}@keyframes glow{50%{background:#fc8;opacity:.6}}@keyframes slide{to{transform:translateX(200px)}}
            #spins{left:700px;top:40px;width:40px;height:40px;background:#c33;animation:turn 1s linear infinite}.slides{animation:slide .6s linear forwards}
            #it{width:160px;height:40px;display:block;animation:glow 1s infinite}</style>
            <div class=at id=spins></div><div id=above style="height:120px"></div><div id=flow style="margin-left:300px;width:160px"><button id=it>Move me</button></div>
            <div style="height:3000px"></div><div id=far>Far down</div>"#
        }
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

/// Has the page count, from now on, how many times it is to come back.
fn counts(desk: &mut Desk) {
    desk.js(
        "(() => { if (globalThis.nyxCount) return; const c = globalThis.nyxCount = { later: 0, frames: 0 };
        const [later, frame] = [globalThis.setTimeout, globalThis.requestAnimationFrame];
        globalThis.setTimeout = (...a) => { c.later++; return later(...a); };
        globalThis.requestAnimationFrame = (...a) => { c.frames++; return frame(...a); }; })()",
    );
}

/// How many timers and frames were asked for since the last time.
fn counted(desk: &mut Desk) -> (usize, usize) {
    let said = desk.js("(() => { const c = nyxCount, was = `${c.later} ${c.frames}`; [c.later, c.frames] = [0, 0]; return was; })()");
    let (later, frames) = said.split_once(' ').unwrap();
    (later.parse().unwrap(), frames.parse().unwrap())
}

/// Nothing in the page is due for Pilot, and nothing comes from it.
fn is_at_rest(desk: &mut Desk, what: &str) {
    desk.pass(500);
    counted(desk);
    let told = desk.told;
    desk.pass(1000);
    assert_eq!((counted(desk), desk.told - told), ((0, 0), 0), "{what}: timers and frames, and what is told");
}

/// Where A is from left to right in the next moments, each place once.
fn way(desk: &mut Desk, ms: u64) -> Vec<f64> {
    let (by, mut way) = (std::time::Instant::now() + std::time::Duration::from_millis(ms), Vec::new());
    while std::time::Instant::now() < by {
        desk.pass(5);
        let x = desk.shown(Slot::A).expect("it shows")[0];
        if way.last() != Some(&x) {
            way.push(x);
        }
    }
    way
}

/// What is pinned costs a page nothing while nothing moves it.
pub fn rests(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/still");
    counts(&mut desk);
    // The pointer rests over an element that nothing is pinned of.
    let (x, y) = desk.middle("#it");
    desk.moves(x, y);
    assert!(desk.under().is_some());
    is_at_rest(&mut desk, "under the pointer");
    desk.pick("#it");
    desk.moves(900.0, 650.0);
    is_at_rest(&mut desk, "pinned");
    let (_, refs) = desk.give();
    is_at_rest(&mut desk, "given");
    assert!(desk.points(&refs[0], "Watch this"));
    is_at_rest(&mut desk, "marked");
    // It is followed, and rests again there.
    desk.js("it.style.marginLeft = '50px'");
    desk.until("it is followed", |desk| desk.shown(Slot::A).is_some_and(|at| at[0] > 340.0));
    desk.is_on(Slot::A, "#it", 1.0);
    is_at_rest(&mut desk, "moved");
    // What is written elsewhere, without an end, is looked at now and then and
    // told of never.
    let told = desk.told;
    desk.js("globalThis.nyxWrites = setInterval(() => far.textContent = Math.random(), 10)");
    desk.pass(500);
    counted(&mut desk);
    desk.pass(1000);
    let (later, frames) = counted(&mut desk);
    assert!(later <= 12 && frames <= 12 && desk.told == told, "{later} timers, {frames} frames, {} told", desk.told - told);
    desk.js("clearInterval(nyxWrites)");
    // Out of view it rests too, and is there again when it is back.
    desk.js("scrollTo({ top: 1500, behavior: 'instant' })");
    desk.until("it is away", |desk| desk.shown(Slot::A).is_none());
    is_at_rest(&mut desk, "away");
    desk.js("scrollTo({ top: 0, behavior: 'instant' })");
    desk.until("it is back", |desk| desk.shown(Slot::A).is_some());
    is_at_rest(&mut desk, "back");
    // Nobody sees the page: it does nothing for what goes on in it, and what is
    // drawn once it shows again is where that is by then.
    let area = desk.sees.area.take();
    desk.settle();
    counted(&mut desk);
    let told = desk.told;
    desk.js("it.style.marginLeft = '90px'");
    desk.pass(1000);
    assert_eq!((counted(&mut desk), desk.told), ((0, 0), told), "not seen");
    assert!(!desk.is_gone(Slot::A));
    desk.sees.area = area;
    assert_eq!(desk.shown(Slot::A), None, "where it was before is not told for now");
    desk.until("it is known again", |desk| desk.shown(Slot::A).is_some());
    desk.is_on(Slot::A, "#it", 1.0);
    is_at_rest(&mut desk, "seen again");
    // With Pilot closed nothing is left of it.
    desk.close();
    desk.js("it.style.marginLeft = '0px'");
    is_at_rest(&mut desk, "closed");
}

/// Whatever moves an element, what is drawn goes with it, and no oftener than
/// the page draws.
pub fn moved(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/still");
    counts(&mut desk);
    desk.pick("#it");
    desk.moves(900.0, 650.0);
    is_at_rest(&mut desk, "pinned");
    let from = desk.shown(Slot::A).unwrap();
    // A style sheet of the page's gets another rule: nobody tells of that.
    for (rule, what) in [("#above{height:200px!important}", "lower"), ("#it{width:240px!important}", "wider"), ("#it{width:90px!important}", "narrower"), ("#it{width:160px!important}", "as wide")] {
        desk.js(&format!("sheet.sheet.insertRule({rule:?}, sheet.sheet.cssRules.length)"));
        let want = desk.at("#it", 1.0);
        desk.until(what, |desk| near(desk.shown(Slot::A).unwrap(), want, 1.0));
        is_at_rest(&mut desk, what);
    }
    assert!((desk.shown(Slot::A).unwrap()[1] - from[1] - 80.0).abs() < 0.1);
    // It goes slowly, each time by another way. Where it is on its way shows.
    for (script, what) in [
        ("flow.style.transition = 'margin-left .6s linear', flow.style.marginLeft = '500px'", "a transition"),
        ("flow.style.transition = 'none', flow.style.marginLeft = '300px', flow.className = 'slides'", "an animation"),
        ("flow.className = '', flow.animate([{ transform: 'none' }, { transform: 'translateX(200px)' }], { duration: 600, fill: 'forwards' })", "an animation of a script"),
        ("flow.getAnimations().forEach((a) => a.cancel()), (() => { let n = 0; const go = () => { flow.style.marginLeft = `${300 + ++n * 5}px`; if (n < 40) requestAnimationFrame(go); }; go(); })()", "a script"),
    ] {
        desk.js("flow.style.marginLeft = '300px'");
        desk.settle();
        counted(&mut desk);
        let told = desk.told;
        desk.js(script);
        let way = way(&mut desk, 1000);
        let between = way.iter().filter(|x| (305.0..495.0).contains(*x)).count();
        assert!(between >= 5, "{what}: {way:?}");
        let (told, (_, frames)) = (desk.told - told, counted(&mut desk));
        assert!(told <= frames + 1, "{what}: told {told} times in {frames} frames");
        desk.settle();
        assert!((desk.shown(Slot::A).unwrap()[0] - 500.0).abs() < 0.1, "{what}: {:?}", desk.shown(Slot::A));
        desk.is_on(Slot::A, "#it", 1.0);
        is_at_rest(&mut desk, what);
    }
}
