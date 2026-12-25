//! What the mouse does beside a plain click, on pages made as real sites make
//! theirs: menus, boards, lists, sliders.

use super::*;
use crate::webview::testsite::flow;

/// The pages of these scenarios; `None` for any other path.
pub(super) fn page(path: &str) -> Option<&'static str> {
    Some(match path {
        // One menu opens by a script, the other by its style alone.
        "/menu" => {
            r##"<style>ul{margin:0}.by-style ul{display:none}.by-style:hover ul{display:block}</style>
            <div id=wrap style="width:200px"><button>Products</button><ul id=menu hidden><li><a href="#lamps" onclick="out.textContent='lamps'">Lamps</a></ul></div><p>Between
            <div class=by-style style="width:200px"><button>Services</button><ul><li><a href="#repair" onclick="out.textContent='repair'">Repair</a></ul></div>
            <button>Quiet</button>
            <script>wrap.onmouseenter = () => { menu.hidden = false; }; wrap.onmouseleave = () => { menu.hidden = true; };</script>"##
        }
        // A board with the browser's own drag and drop.
        "/board" => {
            r#"<style>.col{float:left;width:220px;min-height:200px;margin:8px;background:#eee}.card{margin:8px;padding:12px;background:#fff}</style>
            <div class=col id=todo><h2>To do</h2><div class=card draggable=true id=a>Fix login</div><div class=card draggable=true id=b>Write help</div></div>
            <div class=col id=done><h2>Done</h2><div class=card draggable=true id=c>Set up</div></div><div class=col id=shut><h2>Closed</h2><div class=card draggable=true id=d>Old one</div></div>
            <p id=ends style="clear:both">ends 0</p><script>let ended = 0, clicked = 0;
            for (const card of document.querySelectorAll('.card')) {
              card.ondragstart = (e) => { e.dataTransfer.setData('text/plain', card.id); e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setDragImage(card, 0, 0); card.classList.add('dragging'); };
              card.ondragend = () => { card.classList.remove('dragging'); ends.textContent = 'ends ' + ++ended + ', clicks ' + clicked; };
              card.onclick = () => { clicked++; };
            }
            for (const col of [todo, done]) {
              col.ondragover = (e) => { e.preventDefault(); e.dataTransfer.dropEffect = 'move'; if (!col.told) fetch('/over'); col.told = true; };
              col.ondrop = (e) => { e.preventDefault(); const card = document.getElementById(e.dataTransfer.getData('text/plain')); col.append(card); out.textContent = card.textContent + ' is in ' + col.id; };
            }</script>"#
        }
        // A list that is sorted and a slider that is moved by pointer events,
        // one with the pointer kept and one with what the whole page hears; and
        // the browser's own slider.
        "/sort" => {
            r#"<style>#list{width:200px;padding:0}li{list-style:none;padding:12px;margin:4px;background:#eee;touch-action:none}#track{position:relative;width:300px;height:20px;background:#ddd}#knob{position:absolute;left:0;top:0;width:20px;height:20px;background:#06c}</style>
            <ul id=list><li tabindex=0>One<li tabindex=0>Two<li tabindex=0>Three</ul><div id=track><div id=knob role=slider aria-label=Volume tabindex=0 aria-valuenow=0></div></div>
            <p><label>Size <input type=range id=range min=0 max=100 value=20 style="width:216px"></label><p id=size>size 20<p id=order><script>
            const told = () => { order.textContent = 'order ' + [...list.children].map((li) => li.textContent.trim()).join(' '); }; told();
            for (const li of list.children) {
              let from = null, drags = false;
              li.onpointerdown = (e) => { li.setPointerCapture(e.pointerId); from = e.clientY; };
              li.onpointermove = (e) => { if (from === null) return; if (!drags && Math.abs(e.clientY - from) < 5) return; if (!drags) fetch('/sorting'); drags = true; li.style.transform = `translateY(${e.clientY - from}px)`; li.at = e.clientY; };
              li.onpointerup = () => { if (drags) { const others = [...list.children].filter((o) => o !== li); const next = others.find((o) => { const b = o.getBoundingClientRect(); return li.at < b.top + b.height / 2; }); list.insertBefore(li, next ?? null); } li.style.transform = ''; from = null; drags = false; told(); };
              li.onclick = () => { out.textContent = 'clicked ' + li.textContent; };
            }
            knob.onmousedown = (e) => { e.preventDefault(); const from = e.clientX - knob.offsetLeft;
              const move = (e) => { const x = Math.max(0, Math.min(280, e.clientX - from)); knob.style.left = x + 'px'; knob.setAttribute('aria-valuenow', x); out.textContent = 'volume ' + x; };
              const up = () => { removeEventListener('mousemove', move); removeEventListener('mouseup', up); };
              addEventListener('mousemove', move); addEventListener('mouseup', up); };
            range.onchange = () => { size.textContent = 'size ' + range.value; };</script>"#
        }
        // Where it goes to is far below; the pointer is kept by what is dragged,
        // which alone hears of it; and a slider in a page inside this one.
        "/far" => {
            r#"<div draggable=true id=card style="width:200px;padding:12px;background:#ddd">Parcel</div><div id=dial tabindex=0 style="width:100px;height:24px;background:#ccc">Dial</div>
            <iframe style="position:absolute;left:300px;top:0;width:300px;height:100px;border:0" srcdoc="<body style='margin:0'><div id=s style='width:40px;height:40px;background:red'></div><script>s.onmousedown = () => { onmousemove = (e) => { parent.out.textContent = 'inner ' + e.clientX; }; onmouseup = () => { onmousemove = null; }; };</script>"></iframe>
            <button id=late disabled>Late</button><div style="height:3000px"></div><div id=box tabindex=0 style="width:200px;height:80px;background:#eee">Depot</div><script>
            card.ondragstart = (e) => e.dataTransfer.setData('text/plain', 'parcel'); box.ondragover = (e) => e.preventDefault(); box.ondrop = (e) => { e.preventDefault(); out.textContent = 'got ' + e.dataTransfer.getData('text/plain'); };
            let from = null; dial.onpointerdown = (e) => { dial.setPointerCapture(e.pointerId); from = e.clientX; }; dial.onpointermove = (e) => { if (from !== null) out.textContent = 'dial ' + (e.clientX - from); }; dial.onpointerup = () => { from = null; };</script>"#
        }
        // Files as a file manager shows them.
        "/files-list" => {
            r##"<style>.f{padding:10px;width:200px;cursor:pointer;user-select:none}</style><div class=f>report.txt</div><div class=f>notes.txt</div><div class=f>photo.png</div><div class=f>last.txt</div>
            <a href="/elsewhere">Elsewhere</a> <button id=plain>Plain</button><p id=picked>picked none<ul id=menu hidden><li><button onclick="out.textContent='renamed'">Rename</button></ul><script>
            const files = [...document.querySelectorAll('.f')]; let first = 0;
            files.forEach((f, i) => {
              f.onclick = (e) => { const range = e.shiftKey ? [Math.min(first, i), Math.max(first, i)] : [i, i]; if (!e.shiftKey) first = i;
                picked.textContent = 'picked ' + files.slice(range[0], range[1] + 1).map((o) => o.textContent).join(' ') + (e.metaKey ? ' meta' : '') + (e.ctrlKey ? ' ctrl' : '') + (e.altKey ? ' alt' : ''); };
              f.ondblclick = (e) => { out.textContent = 'opened ' + f.textContent + ' ' + e.detail; };
              f.oncontextmenu = (e) => { e.preventDefault(); menu.hidden = false; out.textContent = 'menu of ' + f.textContent + ' button ' + e.button; };
            });</script>"##
        }
        // What sends a form without a click on its button.
        "/sends" => {
            r#"<form id=f action="/sent" method=post><input type=hidden name=what value=order><div id=box style="width:200px;height:80px;background:#eee">Drop here</div><button>Send it</button></form>
            <div draggable=true id=card style="width:120px;padding:12px;background:#ddd">Order 7</div><div id=grip tabindex=0 style="width:120px;padding:12px;background:#ccc">Grip</div><script>
            card.ondragstart = (e) => e.dataTransfer.setData('text/plain', 'x'); box.ondragover = (e) => e.preventDefault(); box.ondrop = (e) => { e.preventDefault(); f.requestSubmit(); };
            grip.onpointerdown = (e) => { addEventListener('pointerup', () => f.requestSubmit(), { once: true }); };</script>"#
        }
        _ => return None,
    })
}

/// The reference of what is called `name` in the text of a page.
fn of(page: &str, name: &str) -> String {
    let mark = page.split("[e").find(|m| m.contains(&format!(" {name}]"))).unwrap_or_else(|| panic!("no {name} in {page}"));
    format!("e{}", mark.split(' ').next().unwrap())
}

/// A menu that opens under the mouse stays open for the next command.
pub(super) fn menus(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/menu");
    let chrome = !said.contains("this page is in WebKit");
    let products = mark(&said, "Products");
    let menu = rig.web(&["hover", &products, "--read"], None);
    assert!(menu.starts_with(&format!("ok  “Test”, hovered {products} “Products”")), "{menu}");
    let clicked = does(rig, &["click", &of(&menu, "Lamps")]);
    assert!(clicked.starts_with("ok"), "{clicked}");
    shows(rig, "lamps");
    // The first one closes, as the mouse goes elsewhere.
    let quiet = mark(&said, "Quiet");
    let away = rig.web(&["hover", &quiet, "--read"], None);
    assert!(!away.contains(" Lamps]") && !away.contains("nothing on the page changed yet"), "{away}");
    // A style alone needs a real mouse.
    let services = rig.web(&["hover", &mark(&said, "Services")], None);
    assert_eq!(services.contains("nothing on the page changed yet, and this hover started no load"), !chrome, "{services}");
    assert_eq!(services.contains("nyx web open --chrome"), !chrome, "{services}");
    let page = rig.web(&["read"], None);
    assert_eq!(page.contains("Repair"), chrome, "{page}");
    rig.web(&["hover", &quiet], None);
    let again = rig.web(&["hover", &quiet], None);
    assert!(again.contains("nothing on the page changed yet"), "{again}");
}

/// Cards of a board go to another column with the browser's own drag and drop.
pub(super) fn board(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/board");
    let (fix, help, set, old) = (mark(&said, "Fix login"), mark(&said, "Write help"), mark(&said, "Set up"), mark(&said, "Old one"));
    let done = rig.web(&["drag", &fix, "--to", &set, "--read"], None);
    assert!(done.starts_with(&format!("ok  “Test”, dragged {fix} “Fix login” to {set} “Set up”")), "{done}");
    assert!(done.contains("Fix login is in done") && done.contains("ends 1, clicks 0"), "{done}");
    let point = rig.web(&["drag", &help, "--to", "340,150"], None);
    assert!(point.starts_with(&format!("ok  “Test”, dragged {help} “Write help” to ")), "{point}");
    shows(rig, "Write help is in done");
    // Where nothing takes it.
    let shut = rig.web(&["drag", &fix, "--to", &old], None);
    assert!(shut.contains("\nnote  the page takes nothing there, so it was let go without a drop"), "{shut}");
    shows(rig, "ends 3, clicks 0");
    shows(rig, "Write help is in done");
    assert!(does(rig, &["click", &old]).starts_with("ok"), "the mouse works as before");
}

/// Lists and sliders that follow the pointer.
pub(super) fn sorting(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/sort");
    let (one, three) = (mark(&said, "One"), mark(&said, "Three"));
    let sorted = rig.web(&["drag", &one, "--to", &three], None);
    assert!(sorted.starts_with(&format!("ok  “Test”, dragged {one} “One” to {three} “Three”")), "{sorted}");
    let page = rig.web(&["read"], None);
    assert!(page.contains("order Two One Three") || page.contains("order Two Three One"), "{page}");
    assert!(!page.contains("clicked"), "a drag is no click: {page}");
    let back = rig.web(&["drag", &one, "--by", "0,-110", "--read"], None);
    assert!(back.contains(&format!("dragged {one} “One” by 0,-110")) && back.contains("order One Two Three"), "{back}");
    let knob = mark(&said, "Volume");
    let volume = rig.web(&["drag", &knob, "--by", "120,0", "--read"], None);
    assert!(volume.contains("volume 120"), "{volume}");
    let size = mark(&said, "Size");
    let moved = rig.web(&["drag", &size, "--by", "100,0", "--read"], None);
    assert!(moved.contains("size 70"), "{moved}");
    let far = rig.web(&["drag", &one, "--by", "5000,0"], None);
    assert!(far.starts_with("error  ") && far.contains("is outside the page as it shows"), "{far}");
    shows(rig, "order One Two Three");
}

/// An end that is far away, a pointer that is kept, and a page inside this one.
pub(super) fn far(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/far");
    let chrome = !said.contains("this page is in WebKit");
    let dial = rig.web(&["drag", &mark(&said, "Dial"), "--by", "60,300", "--read"], None);
    assert!(dial.contains("dial 60\n") || dial.ends_with("dial 60"), "{dial}");
    let inner = rig.web(&["drag", "--at", "320,20", "--by", "100,0"], None);
    if chrome {
        assert!(inner.starts_with("ok  “Test”, dragged <div> at 320,20 by 100,0"), "{inner}");
        shows(rig, "inner 120");
    } else {
        assert!(inner.starts_with("error  ") && inner.contains("is in a page inside this one, where NyX can only click"), "{inner}");
    }
    let parcel = rig.web(&["drag", &mark(&said, "Parcel"), "--to", &mark(&said, "Depot"), "--read"], None);
    assert!(parcel.contains("got parcel"), "{parcel}");
}

/// A double click, a right click and keys that are held.
pub(super) fn clicks(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/files-list");
    let page = rig.web(&["read"], None);
    let (report, photo) = (of(&page, "report.txt"), of(&page, "photo.png"));
    let twice = rig.web(&["click", &report, "--double"], None);
    assert!(twice.starts_with(&format!("ok  “Test”, double-clicked {report} “report.txt”")), "{twice}");
    shows(rig, "opened report.txt 2");
    let range = rig.web(&["click", &photo, "--with", "shift", "--read"], None);
    assert!(range.contains(&format!("clicked {photo} “photo.png” with shift")) && range.contains("picked report.txt notes.txt photo.png"), "{range}");
    let all = rig.web(&["click", &photo, "--with", "command,option,control", "--read"], None);
    assert!(all.contains("picked photo.png meta ctrl alt"), "{all}");
    let menu = rig.web(&["click", &photo, "--right", "--read"], None);
    assert!(menu.starts_with(&format!("ok  “Test”, right-clicked {photo} “photo.png”")) && menu.contains("menu of photo.png button 2") && !menu.contains("no menu of its own"), "{menu}");
    does(rig, &["click", &of(&menu, "Rename")]);
    shows(rig, "renamed");
    let none = rig.web(&["click", &mark(&said, "Plain"), "--right"], None);
    assert!(none.contains("\nnote  the page shows no menu of its own there"), "{none}");
    // A link in another window is none this page has.
    let link = mark(&said, "Elsewhere");
    let window = rig.web(&["click", &link, "--with", "command"], None);
    assert!(window.starts_with("error  ") && window.contains("is a link"), "{window}");
    let away = rig.web(&["click", &link, "--double"], None);
    assert!(away.starts_with("ok"), "{away}");
    assert_eq!(server.times("GET", "/elsewhere"), 1);
}

/// A flow keeps what the mouse did, and finds what it was done to again.
pub(super) fn again(rig: &mut dyn Drives) {
    for (path, steps, end) in [
        ("/menu", &[&["hover", "Products"][..], &["click", "Lamps"]][..], "lamps"),
        ("/board", &[&["drag", "Fix login", "--to", "Set up"]], "Fix login is in done"),
        ("/sort", &[&["drag", "Volume", "--by", "120,0"]], "volume 120"),
        ("/files-list", &[&["click", "report.txt", "--double"], &["click", "photo.png", "--with", "shift"]], "picked report.txt notes.txt photo.png"),
    ] {
        let (_server, _) = open(rig, path);
        for step in steps {
            let page = rig.web(&["read"], None);
            // The names of a step stand for the references they have now.
            let words: Vec<String> = step.iter().enumerate().map(|(i, w)| if i == 1 || (i == 3 && step[2] == "--to") { of_mark(&page, w) } else { w.to_string() }).collect();
            let said = does(rig, &words.iter().map(String::as_str).collect::<Vec<_>>());
            assert!(said.starts_with("ok"), "{said}");
        }
        let saved = flow(rig, &["save", "mouse", "--replace", "--done-text", end], "");
        assert!(saved.starts_with("ok"), "{saved}");
        let ran = flow(rig, &["run", "mouse"], "");
        assert!(ran.starts_with("ok"), "{ran}");
        shows(rig, end);
    }
    // What is at a bare point cannot be found again.
    let (_server, said) = open(rig, "/board");
    rig.web(&["drag", &mark(&said, "Write help"), "--to", "340,190"], None);
    let saved = flow(rig, &["save", "mouse", "--replace"], "");
    assert!(saved.contains("step 2, drag element “Write help” to a point, cannot be found again: of what it is dragged to: it is no element with a reference"), "{saved}");
}

/// As `of`, for a name that is followed by more in its mark.
fn of_mark(page: &str, name: &str) -> String {
    let mark = page.split("[e").find(|m| m.contains(&format!(" {name}]")) || m.contains(&format!(" {name}:"))).unwrap_or_else(|| panic!("no {name} in {page}"));
    format!("e{}", mark.split(' ').next().unwrap())
}

/// The person takes the page over with a card or an entry in the air: nothing
/// is dropped, and nothing is held any more.
pub(super) fn called_off(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/board");
    let said_of = rig.taken_over(&["drag", &mark(&said, "Fix login"), "--to", &mark(&said, "Set up")], &|| server.times("GET", "/over") > 0);
    assert!(said_of.starts_with("paused  the person took over, the drag of e") && said_of.contains("was called off"), "{said_of}");
    rig.hands_back();
    let page = rig.web(&["read"], None);
    assert!(page.contains("nothing") && page.contains("ends 1, clicks 0") && !page.contains(" is in "), "{page}");

    let (server, said) = open(rig, "/sort");
    let (one, two, three) = (mark(&said, "One"), mark(&said, "Two"), mark(&said, "Three"));
    let said_of = rig.taken_over(&["drag", &one, "--to", &three], &|| server.times("GET", "/sorting") > 0);
    assert!(said_of.contains("was called off"), "{said_of}");
    rig.hands_back();
    let page = rig.web(&["read"], None);
    assert!(page.contains("order One Two Three") && !page.contains("clicked"), "{page}");
    // No button is down: the mouse passes over the list and moves nothing.
    rig.web(&["hover", &two], None);
    assert!(rig.web(&["click", &two, "--read"], None).contains("clicked Two"));
    shows(rig, "order One Two Three");
}

/// A form is sent by nothing the person was not asked about.
pub(super) fn sends(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/sends");
    let asks = said.contains("this page is in WebKit");
    let card = mark(&said, "Order 7");
    let dropped = rig.web(&["drag", &card, "--to", "100,40"], None);
    assert!(dropped.starts_with("ok") || dropped.starts_with("error"), "{dropped}");
    if asks {
        assert!(dropped.contains("was not sent"), "{dropped}");
        assert_eq!(server.times("POST", "/sent"), 0);
        let grip = rig.web(&["drag", &mark(&said, "Grip"), "--by", "60,0"], None);
        assert!(grip.contains("was not sent"), "{grip}");
        assert_eq!(server.times("POST", "/sent"), 0);
        let button = mark(&said, "Send it");
        let asked = rig.web(&["click", &button, "--double"], None);
        assert!(asked.starts_with("needs-permission"), "{asked}");
        assert_eq!(server.times("POST", "/sent"), 0);
        assert!(rig.allows());
        let sent = rig.web(&["wait", asked.split_whitespace().nth(1).unwrap()], None);
        assert!(sent.starts_with("ok"), "{sent}");
    } else {
        // There the person is asked nothing, and it is sent once.
        let _ = open(rig, "/sends");
        let (server, said) = open(rig, "/sends");
        let sent = rig.web(&["click", &mark(&said, "Send it"), "--double"], None);
        assert!(sent.starts_with("ok"), "{sent}");
        assert_eq!(server.times("POST", "/sent"), 1);
        return;
    }
    assert_eq!(server.times("POST", "/sent"), 1);
}
