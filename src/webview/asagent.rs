//! What a page does when an agent uses it, beside what `nyx web` said it did:
//! small pages made as real sites make theirs, in both engines. By name:
//! `cargo test -p nyx --test webkit -- --ignored agent-` and
//! `cargo test -p nyx --bin nyx webview::chrome::tab::tests::agent_ -- --ignored`.

use std::time::Duration;

use crate::webview::testsite::{Drives, Request, Server, html};

mod mouse;

type Scenario = fn(&mut dyn Drives);

pub const SCENARIOS: [(&str, Scenario); 48] = [
    ("agent-keys", keys),
    ("agent-suggestion", suggestion),
    ("agent-pointed-at", pointed_at),
    ("agent-keyup", keyup),
    ("agent-editor", editor),
    ("agent-unread-answer", unread_answer),
    ("agent-words", words),
    ("agent-incomplete-form", incomplete_form),
    ("agent-leaves", leaves),
    ("agent-lines", lines),
    ("agent-unnamed", unnamed),
    ("agent-labels", labels),
    ("agent-taken-over", taken_over),
    ("agent-steps", steps),
    ("agent-routes", routes),
    ("agent-list-in-view", list_in_view),
    ("agent-files", files),
    ("agent-windows", windows),
    ("agent-other-row", other_row),
    ("agent-days", days),
    ("agent-slow-suggestions", slow_suggestions),
    ("agent-accents", accents),
    ("agent-popover", popover),
    ("agent-empty-window", empty_window),
    ("agent-commas", commas),
    ("agent-used-again", used_again),
    ("agent-under-the-mouse", under_the_mouse),
    ("agent-same-thing", same_thing),
    ("agent-set-back", set_back),
    ("agent-debounced", debounced),
    ("agent-frames", frames),
    ("agent-pdf", pdf),
    ("agent-states", states),
    ("agent-copies", copies),
    ("agent-month", month),
    ("agent-live", live),
    ("agent-numbered", numbered),
    ("agent-question", question),
    ("agent-typed-away", typed_away),
    ("agent-code", code),
    ("agent-mouse-menus", mouse::menus),
    ("agent-mouse-board", mouse::board),
    ("agent-mouse-sorting", mouse::sorting),
    ("agent-mouse-far", mouse::far),
    ("agent-mouse-clicks", mouse::clicks),
    ("agent-mouse-again", mouse::again),
    ("agent-mouse-called-off", mouse::called_off),
    ("agent-mouse-sends", mouse::sends),
];

/// One page that says `Invoice 8841`.
pub(super) const PDF: &str = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 200]/Contents 4 0 R/Resources<</Font<</F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>>>>>endobj\n4 0 obj<</Length 44>>stream\nBT /F1 24 Tf 40 100 Td (Invoice 8841) Tj ET  \nendstreamendobj\nxref\n0 5\n0000000000 65535 f \n0000000009 00000 n \n0000000052 00000 n \n0000000101 00000 n \n0000000252 00000 n \ntrailer<</Size 5/Root 1 0 R>>\nstartxref\n342\n%%EOF\n";

const OUT: &str = "<p id=out>nothing</p>";

fn page(r: &Request, _: u16) -> (String, String) {
    let body = match r.path.split('?').next().unwrap_or_default() {
        "/keys" => {
            r##"<form onsubmit="event.preventDefault();out.textContent='sent '+this.q.value"><input name=q aria-label=Query></form>
            <a href="#there" onclick="out.textContent='followed'">Link</a><button onclick="out.textContent='pressed'">Button</button>
            <input type=checkbox aria-label=Check onchange="out.textContent='checked '+this.checked">
            <button onclick="box.showModal()">Open</button><dialog id=box onclose="out.textContent='closed'">In front</dialog>"##
        }
        // A list that goes when its field loses the focus, and keeps it from
        // doing so while the mouse is down in the list.
        "/suggestion" => {
            r#"<div id=root><label>City <input id=q></label><div id=list></div></div><script>
            q.oninput = () => { list.innerHTML = ['Hanoi', 'Haiphong'].map((x) => `<button data-x="${x}">${x}</button>`).join(''); };
            q.onblur = () => list.replaceChildren();
            root.addEventListener('mousedown', (e) => { if (e.target.dataset.x) e.preventDefault(); });
            root.addEventListener('click', (e) => { if (e.target.dataset.x) out.textContent = 'chose ' + e.target.dataset.x; });</script>"#
        }
        // Chooses only what the mouse was over, as known after a render.
        "/pointed-at" => {
            r#"<div role=listbox aria-label=Fruit><div role=option>Apple</div><div role=option>Pear</div></div><script>let over = null;
            for (const o of document.querySelectorAll('[role=option]')) { o.onmousemove = () => setTimeout(() => { over = o; }); o.onclick = () => { if (over === o) out.textContent = 'chose ' + o.textContent; }; }</script>"#
        }
        // Takes the text at a keyup, and clears what it did not take.
        "/keyup" => {
            r#"<input aria-label=Day onkeyup="this.taken = this.value" onblur="this.value = this.taken ?? ''; out.textContent = 'has ' + this.value"><button>Next</button>"#
        }
        // Draws its text from a model of its own.
        "/editor" => {
            r#"<div id=e contenteditable aria-label=Message></div><script>let model = '';
            e.addEventListener('beforeinput', (i) => { i.preventDefault(); if (i.inputType === 'insertText') model += i.data; e.textContent = model; out.textContent = 'model ' + model; });</script>"#
        }
        "/unread" => r#"<button onclick="fetch('/saved', { method: 'POST' }).then((r) => { out.textContent = r.ok ? 'saved' : 'failed'; })">Save</button>"#,
        "/words" => {
            r#"<div role=combobox aria-label=Rows tabindex=0>25 rows</div><button aria-label=Cart>3 items</button><p>Price $19<sup>99</sup></p>
            <svg width=300 height=60><text y=30>Revenue 480</text></svg>"#
        }
        // Saves when the field is left, also for nothing.
        "/leaves" => r#"<input aria-label=Price onblur="out.textContent='saved '+this.value"><p id=text>Some words</p>"#,
        // Return sends what is there; the text comes from a model of its own.
        "/chat" => {
            r#"<div id=e contenteditable aria-label=Message></div><script>let model = [''];
            e.addEventListener('keydown', (k) => { if (k.key === 'Enter') { k.preventDefault(); out.textContent = 'sent'; } });
            e.addEventListener('beforeinput', (i) => { i.preventDefault(); if (i.inputType === 'insertText') model = (model.join('/') + i.data).split(/[\n/]/); else if (i.inputType === 'insertParagraph') model.push('');
              e.textContent = model.join(' '); out.textContent = 'model ' + model.join('/'); });</script>"#
        }
        // Drawn as something to press, with nothing that says so.
        "/unnamed" => {
            r#"<style>.p{cursor:pointer}</style><div class=p onclick="out.textContent='card'"><b>Clickable</b> card</div><div tabindex=0>Reached by keys</div>
            <div role=slider tabindex=0 aria-label=Volume aria-valuenow=5></div><ul role=tree><li role=treeitem>Branch</ul>
            <div class=p onclick="out.textContent='row'"><input type=checkbox aria-label=Pick onclick="event.stopPropagation()"><span>From Anna</span> <span>Hello there</span></div>
            <label class=p><input type=checkbox> Agree</label><button class=p><span>Real</span></button><h2 class=p>Heading</h2><pre tabindex=0>some code</pre>"#
        }
        // Boxes, round buttons and files that the page draws itself.
        "/labels" => {
            r##"<style>label,.p{cursor:pointer}label input{display:none}.p{display:inline-block;width:24px;height:24px}</style>
            <label>Choose a file<input type=file onchange="out.textContent = 'got ' + this.files[0].name"></label>
            <div onchange="out.textContent = 'background ' + this.querySelector(':checked').value"><label><input type=radio name=b value=kept checked><span>Keep it</span></label>
            <label><input type=radio name=b value=clear><span>Make it clear</span></label></div>
            <label for=terms>Accept the terms</label><input type=checkbox id=terms style="visibility:hidden" onchange="out.textContent = 'terms ' + this.checked">
            <label><input type=checkbox disabled><span>Not today</span></label> <label class=q>Name <input name=who style="display:inline"></label>
            <span class="p modal-close" onclick="out.textContent = 'closed'"></span> <button><svg width=9 height=9><use href="#icon-search"></use></svg></button>
            <button><b title="Next picture">›</b></button> <div class=p style="width:600px;height:200px"></div>"##
        }
        "/wrapped" => r#"<body style="cursor:pointer" onclick="1"><p>Only words</p><p>And more</p>"#,
        // Busy with the mouse that comes, for as long as its server takes.
        "/busy" => {
            r#"<button onmousemove="const x = new XMLHttpRequest(); x.open('GET', '/moved', false); x.send()" onclick="fetch('/clicked')">Pay</button>"#
        }
        "/moved" => {
            std::thread::sleep(Duration::from_millis(400));
            ""
        }
        "/form" => r#"<form action=/sent><label>Name <input name=n required></label><button>Send</button></form>"#,
        // None of these is held back as the one above, but for the custom message.
        "/forms" => {
            r#"<form action=/unchecked novalidate><input name=n required><button>Unchecked</button></form>
            <form action=/draft><input name=n required><button formnovalidate>Draft</button></form>
            <form action=/custom><input name=n aria-label=Code value=x><button>Custom</button></form>
            <form action=/script id=s><input name=n required><button onclick="s.submit()">Script</button></form>
            <script>document.querySelector('[aria-label=Code]').setCustomValidity('Taken already')</script>"#
        }
        // A form in two steps, which says what is wrong with the first.
        "/steps" => {
            r#"<form id=f novalidate><div id=a><label>Họ và tên <input name=name></label><p id=e role=alert></p><label>Ngày sinh <input name=day type=date></label></div>
            <div id=b hidden><label>Tỉnh <select name=city><option>Chọn<option>Hà Nội<option>Đà Nẵng</select></label></div><button type=button id=next>Tiếp tục</button></form><script>
            next.onclick = () => { const d = new FormData(f); if (!b.hidden) return void (out.textContent = [...d.values()].join('|'));
              if (!d.get('name') || !d.get('day')) return void (e.textContent = 'Vui lòng nhập đủ'); e.textContent = ''; setTimeout(() => { a.hidden = true; b.hidden = false; }, 300); };</script>"#
        }
        // One page whose script shows what its address says, from slow data.
        "/routes" => {
            r#"<nav><a href="?list">Orders</a></nav><main id=m></main><script>
            const go = async () => { const at = location.search; m.textContent = 'Loading'; if (at) await fetch('/slow'); if (at !== location.search) return;
              m.innerHTML = at === '?list' ? '<a href="?one">Order one</a>' : at ? '<h1>The first order</h1>' : '<h1>Home</h1>'; };
            addEventListener('click', (e) => { const a = e.target.closest('a'); if (a) { e.preventDefault(); history.pushState(0, '', a.href); go(); } }); onpopstate = go; go();</script>"#
        }
        "/slow" => {
            std::thread::sleep(Duration::from_millis(700));
            "{}"
        }
        // Only the rows in view are there.
        "/list" => {
            r#"<div id=v style="height:300px;overflow:auto"><div id=i style="height:30000px;position:relative"></div></div><script>
            const draw = () => { const from = Math.floor(v.scrollTop / 30); i.replaceChildren(...Array.from({ length: 11 }, (_, k) => from + k).filter((k) => k < 1000).map((k) => {
              const b = document.createElement('button'); b.style.cssText = `position:absolute;top:${k * 30}px`; b.textContent = 'Call ' + k; b.onclick = () => { out.textContent = 'called ' + k; }; return b; })); };
            v.onscroll = () => requestAnimationFrame(draw); draw();</script>"#
        }
        "/files" => {
            r#"<input type=file id=h multiple hidden onchange="out.textContent = [...this.files].map((f) => f.name + ' ' + f.size).join()"><button onclick="h.click()">Choose</button> <a href=/report>Report</a>"#
        }
        "/report" => return ("200 OK\r\nContent-Type: text/csv\r\nContent-Disposition: attachment; filename=\"báo cáo.csv\"".into(), "a,b\n".into()),
        "/windows" => {
            r#"<a href=/sent target=win>Named</a> <button onclick="window.open('/sent', 'w', 'width=300')">Small</button> <button onclick="fetch('/slow').then(() => window.open('/sent'))">Late</button>
            <button onclick="const w = window.open(''); if (w) w.location = '/sent'">Empty</button>"#
        }
        // Rows that stay, and show another order each once a new one is there.
        "/rows" => {
            r#"<button onclick="list.unshift('Order 0'); show()">Refresh</button><div id=t></div><script>let list = [1, 2, 3, 4].map((n) => 'Order ' + n);
            t.innerHTML = list.map(() => '<div><button></button></div>').join('');
            const show = () => [...t.children].forEach((r, i) => { r.firstChild.textContent = 'Delete ' + list[i]; r.firstChild.onclick = () => { out.textContent = 'deleted ' + list[i]; }; }); show();</script>"#
        }
        // The days of a calendar, and rows to press, that say what they are.
        "/days" => {
            r#"<style>.p{cursor:pointer}</style><table role=grid><tr><td role=gridcell tabindex=-1 class=p onclick="out.textContent='day 14'">14</td><td role=gridcell tabindex=0 class=p>15</td></tr></table>
            <div role=list><div role=listitem class=p tabindex=0>Mail of Anna</div></div>"#
        }
        "/suggestions" => {
            r#"<input id=q aria-label=City><ul id=l></ul><script>q.oninput = async () => { await fetch('/slow'); l.innerHTML = '<li><button>Hanoi</button>'; };</script>"#
        }
        // Its accents stand for themselves, as files of a Mac have them.
        "/accents" => {
            return html(&format!(
                "<select aria-label=City><option>-<option>Hue\u{302}\u{301}</select><button onclick=\"out.textContent='\u{110}a\u{303} \u{111}a\u{323}\u{306}t'\">Book</button>{OUT}"
            ));
        }
        "/popover" => r#"<button popovertarget=p>Info</button><div id=p popover>All about it</div>"#,
        // A list that uses its rows again for the next orders. In each only the
        // row says which one it is.
        "/again" => {
            r#"<button onclick="from += 10; show()">Later orders</button><button onclick="from = 1; show()">First orders</button><table id=t></table><script>let from = 1;
            t.innerHTML = '<tr><td></td><td>Open</td><td><input aria-label=Note></td><td><button>Delete</button></td></tr>'.repeat(3);
            const show = () => [...t.rows].forEach((r, i) => { const n = from + i; r.cells[0].textContent = 'Order ' + n;
              r.querySelector('button').onclick = () => { out.textContent = 'deleted ' + n; }; r.querySelector('input').oninput = () => { out.textContent = 'noted ' + n; };
              r.querySelector('input').onkeydown = () => { out.textContent = 'key in ' + n; }; }); show();</script>"#
        }
        // The row is another one once the mouse is there.
        "/mouse" => {
            r#"<ul><li><span>Order 1</span> <button>Delete</button><li><span>Order 2</span> <button>Delete</button></ul><script>
            for (const b of document.querySelectorAll('button')) { b.onmousemove = () => { b.previousElementSibling.textContent = 'Order 9'; }; b.onclick = () => { out.textContent = 'deleted'; }; }</script>"#
        }
        // Each stays what it is, whatever is counted, priced and told beside it.
        "/ticks" => {
            r#"<button onclick="step()">Tick</button><button id=cart>Cart (2)</button><button id=likes>Like 5</button>
            <div><div class=c><b>Anna</b><span class=a>3 min ago</span><p class=s>Offline</p><button class=f>Follow</button></div><div class=c><b>Bob</b><span class=a>5 min ago</span><p class=s>Offline</p><button class=f>Follow</button></div></div>
            <table><tr><td>BTC<td class=p>61,200.10<td class=t>12:00:01<td><button class=b>Buy</button><tr><td>ETH<td class=p>3,100.00<td class=t>12:00:01<td><button class=b>Buy</button></table>
            <label>City <input id=city></label><label>Short note <span id=left>0/50</span><input id=note></label><label>Email <span id=bad></span><input id=mail></label><script>let n = 0;
            const step = () => { n++; cart.textContent = `Cart (${2 + n})`; likes.textContent = `Like ${5 + n}`; for (const [i, e] of document.querySelectorAll('.a').entries()) e.textContent = `${3 + n + i} min ago`;
              for (const e of document.querySelectorAll('.s')) e.textContent = 'Online'; for (const e of document.querySelectorAll('.f')) e.textContent = 'Following';
              for (const e of document.querySelectorAll('.p')) e.textContent = `${1000 + n}.50`; for (const e of document.querySelectorAll('.t')) e.textContent = `12:00:0${1 + n}`; city.value = 'Hue ' + n; left.textContent = `${n}/50`; bad.textContent = n % 2 ? 'is not right' : ''; };
            for (const b of document.querySelectorAll('button:not(:first-child),.b,.f')) b.onclick = () => { out.textContent = 'pressed ' + (b.closest('.c,tr')?.firstElementChild?.textContent ?? b.id); };</script>"#
        }
        "/back" => {
            r#"<label><input type=checkbox onclick="setTimeout(() => { this.checked = false; })"> Terms</label><label><input type=checkbox> News</label>
            <select aria-label=Size onchange="this.value='S'"><option>S<option>L</select>"#
        }
        "/debounced" => {
            r#"<input id=q aria-label=City><input aria-label=Name><ul id=l></ul><script>let t; q.oninput = () => { clearTimeout(t); t = setTimeout(async () => { await fetch('/slow'); l.innerHTML = '<li><button>Hanoi</button>'; }, 300); };</script>"#
        }
        "/invoice.pdf" => return ("200 OK\r\nContent-Type: application/pdf".into(), PDF.into()),
        "/states" => r#"<button aria-expanded=false onclick="setInterval(() => this.setAttribute('aria-expanded', this.getAttribute('aria-expanded') !== 'true'), 60)">Fold</button>"#,
        // The files that are left move up into the rows there are.
        "/copies" => {
            r#"<ul id=l></ul><script>let all = ['report.pdf', 'report (1).pdf', 'report (2).pdf', 'report (3).pdf'];
            l.innerHTML = '<li><span></span> <button>Delete</button>'.repeat(4);
            const show = () => [...l.children].forEach((r, i) => { r.hidden = !all[i]; r.firstChild.textContent = all[i] ?? ''; r.lastChild.onclick = () => { out.textContent = 'deleted ' + all[i]; all.splice(i, 1); show(); }; }); show();</script>"#
        }
        "/month" => {
            r#"<button onclick="first = -3; show()">Next month</button><table id=t></table><script>let first = 0; t.innerHTML = ('<tr>' + '<td tabindex=0></td>'.repeat(7)).repeat(4);
            const show = () => [...t.querySelectorAll('td')].forEach((d, i) => { const n = (i + first + 30) % 31 + 1; d.textContent = n; d.onclick = () => { out.textContent = 'chose ' + n; }; }); show();</script>"#
        }
        // All of it goes on each tenth of a second.
        "/live" => {
            r#"<p><a href=#a></a><p><a href=#b></a><p><button></button><p><button></button><p><a href=#c></a><article><p id=ends></p><button>Buy</button></article><ul><li><span id=btc></span> <button>Sell</button><li><span id=eth></span> <button>Sell</button></ul><script>let n = 0; const all = document.querySelectorAll('p > a, p > button');
            const show = () => { n++; const s = 10 + n % 50, sign = n % 2 ? '+' : '-';
              [`Bitcoin BTC ${61001 + n}.10`, `Anna live ${1239 + n} watching`, `Bid now 2h 13m ${s}s`, `Buy at ${124 + n}.25 USDT`, `AAPL ${121 + n}.2 ${sign}1.${n % 9}%`].forEach((t, i) => { all[i].textContent = t; });
              ends.textContent = `Ends in 1h 13m ${s}s`; btc.textContent = `BTC ${61001 + n}.10`; eth.textContent = `ETH ${3100 + n}.50`; };
            show(); setInterval(show, 100); for (const b of document.querySelectorAll('a, button')) b.addEventListener('click', () => { out.textContent = 'pressed ' + b.textContent.split(' ')[0]; });</script>"#
        }
        // Each number tells another thing.
        "/numbered" => {
            r#"<button onclick="show(1)">Later</button><p><button class=n></button><p><button class=n></button><ul><li><span class=n></span> <button>Install</button><li><span class=n></span> <button>Install</button></ul><script>
            const show = (n) => [`Delete Order ${4 + n}`, `Remove photo (${1 + n}).jpg`, `Version 1.${2 + n}`, `Version 1.${3 + n}`].forEach((t, i) => { document.querySelectorAll('.n')[i].textContent = t; }); show(0);
            for (const b of document.querySelectorAll('button:not(:first-child),p button')) b.onclick = () => { out.textContent = 'pressed'; };</script>"#
        }
        "/question" => {
            r#"<article><p>Question 1 of 9</p><button onclick="n++; this.previousElementSibling.textContent = `Question ${n} of 9`">Next</button></article><p>One<p>Two<p>Three<script>let n = 1;</script>"#
        }
        "/typed-away" => {
            r#"<select aria-label=Shop onchange="location = '/sent?' + this.value"><option>A<option>B</select><form action=/sent><input type=checkbox name=c aria-label=Stock onchange="this.form.submit()"></form>"#
        }
        "/code" => {
            r#"<input class=d maxlength=1 aria-label=One><input class=d maxlength=1 aria-label=Two><input class=d maxlength=1 aria-label=Three><button onclick="out.textContent = 'code ' + [...d].map((x) => x.value).join('')">Check</button><script>const d = document.querySelectorAll('.d');
            d.forEach((x, i) => { x.onkeydown = (e) => { if (!/^\d$/.test(e.key)) return; e.preventDefault(); x.value = e.key; d[i + 1]?.focus(); }; });</script>"#
        }
        "/frames" => {
            r#"<iframe width=300 height=80 srcdoc="<button style='position:absolute;left:0;top:0;width:200px;height:60px' onclick='document.title=1'>Inside</button>"></iframe><iframe width=300 height=80 src="/inner"></iframe>"#
        }
        "/commas" => r#"<select multiple aria-label=Likes onchange="out.textContent = [...this.selectedOptions].map((o) => o.text).join('|')"><option>Books<option>Travel, food<option>Sport</select>"#,
        "/saved" => return ("200 OK\r\nContent-Type: application/json\r\nCache-Control: no-store".into(), r#"{"saved":true}"#.into()),
        path => mouse::page(path).unwrap_or("<h1>Sent</h1>"),
    };
    html(&format!("{body}{OUT}"))
}

fn open(rig: &mut dyn Drives, path: &str) -> (Server, String) {
    let server = Server::start(page);
    let said = rig.web(&["open", &server.url(path)], None);
    (server, said)
}

/// The reference of what is called `name` in what `open` said.
fn mark(said: &str, name: &str) -> String {
    let line = said.lines().find(|l| l.ends_with(&format!("  {name}"))).unwrap_or_else(|| panic!("no {name:?} in {said}"));
    line.split_whitespace().next().unwrap().into()
}

/// A command whose prompts the person allows.
fn does(rig: &mut dyn Drives, words: &[&str]) -> String {
    let mut said = rig.web(words, None);
    while said.starts_with("needs-permission") {
        assert!(rig.allows());
        let prompt = said.split_whitespace().nth(1).unwrap().to_string();
        said = rig.web(&["wait", &prompt], None);
    }
    said
}

#[track_caller]
fn shows(rig: &mut dyn Drives, text: &str) {
    let page = rig.web(&["read"], None);
    assert!(page.contains(text), "{text:?} in {page}");
}

/// Keys do what they do for a person.
fn keys(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/keys");
    let query = mark(&said, "Query");
    rig.web(&["type", &query, "lamp"], None);
    does(rig, &["press", "Return", &query]);
    shows(rig, "sent lamp");
    does(rig, &["press", "Return", &mark(&said, "Link")]);
    shows(rig, "followed");
    does(rig, &["press", "Return", &mark(&said, "Button")]);
    shows(rig, "pressed");
    does(rig, &["press", "Space", &mark(&said, "Check")]);
    shows(rig, "checked true");
    rig.web(&["click", &mark(&said, "Open")], None);
    rig.web(&["press", "Escape"], None);
    shows(rig, "closed");
}

/// A click whose mousedown the page prevents takes the focus from no field.
fn suggestion(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/suggestion");
    let list = rig.web(&["type", &mark(&said, "City"), "Ha", "--read"], None);
    let (before, _) = list.split_once(" Haiphong]").expect("a suggestion");
    let id = before.rsplit('[').next().unwrap().to_string();
    rig.web(&["click", &id], None);
    shows(rig, "chose Haiphong");
}

/// The mouse is over what it presses, and was a moment before.
fn pointed_at(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/pointed-at");
    rig.web(&["click", &mark(&said, "Pear")], None);
    shows(rig, "chose Pear");
}

/// Typing is heard by a page that listens to keys.
fn keyup(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/keyup");
    rig.web(&["type", &mark(&said, "Day"), "2026-03-04"], None);
    rig.web(&["click", &mark(&said, "Next")], None);
    shows(rig, "has 2026-03-04");
}

/// An editor that keeps its own copy gets what is typed.
fn editor(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/editor");
    rig.web(&["type", &mark(&said, "Message"), "Hello"], None);
    shows(rig, "model Hello");
}

/// An answer that is there is not waited for because the page does not read it.
fn unread_answer(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/unread");
    let said = rig.web(&["click", &mark(&said, "Save"), "--read"], None);
    assert!(said.contains("saved") && !said.contains("not settled"), "{said}");
}

/// What a person sees is in the text, also beside a name.
fn words(rig: &mut dyn Drives) {
    open(rig, "/words");
    let page = rig.web(&["read"], None);
    let missing: Vec<&str> = ["25 rows", "3 items", "Revenue 480"].into_iter().filter(|w| !page.contains(w)).collect();
    assert!(missing.is_empty() && !page.contains("$1999"), "{missing:?} not in {page}");
}

/// A form that the browser will not send is not said to be sent.
fn incomplete_form(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/form");
    let said = does(rig, &["click", &mark(&said, "Send")]);
    assert_eq!(server.times("GET", "/sent"), 0);
    assert!(said.contains("Name"), "names the field that is missing: {said}");

    for (button, path) in [("Unchecked", "/unchecked"), ("Draft", "/draft")] {
        let (server, said) = open(rig, "/forms");
        does(rig, &["click", &mark(&said, button)]);
        shows(rig, "Sent");
        assert_eq!(server.times("GET", path), 1, "{button}");
    }
    let (server, said) = open(rig, "/forms");
    let said = does(rig, &["click", &mark(&said, "Custom")]);
    assert!(said.contains("Taken already") && server.times("GET", "/custom") == 0, "{said}");
    // The browser would hold it back, but the page sends it itself: where the
    // person is asked about forms, they were not about this one.
    let (server, said) = open(rig, "/forms");
    let asks = said.contains("this page is in WebKit");
    let said = rig.web(&["click", &mark(&said, "Script")], None);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(server.times("GET", "/script"), usize::from(!asks), "{said}");
}

/// A click on what takes no focus takes it from the field that has it.
fn leaves(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/leaves");
    rig.web(&["type", &mark(&said, "Price"), "25"], None);
    assert!(!rig.web(&["read"], None).contains("saved"));
    rig.web(&["click", "--at", "20,40"], None);
    shows(rig, "saved 25");
}

/// Lines are typed into a chat without the key that sends it.
fn lines(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/chat");
    rig.web(&["type", &mark(&said, "Message"), "one\ntwo"], None);
    shows(rig, "model one/two");
}

/// What a person sees they can press has a reference, once and by its words.
fn unnamed(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/unnamed");
    let page = rig.web(&["read"], None);
    for want in [" Clickable card]", " Reached by keys]", " Volume: 5]", " Branch]", " From Anna] Hello there", "## [e"] {
        assert!(page.contains(want), "{want:?} in {page}");
    }
    assert!(said.contains(", 9 references") && !page.contains(" some code]"), "{said}\n{page}");
    // Reading again finds the same ones, and no more.
    assert_eq!(rig.web(&["read"], None), page);
    rig.web(&["click", &mark(&said, "Clickable card")], None);
    shows(rig, "card");
    rig.web(&["click", &mark(&said, "From Anna")], None);
    shows(rig, "row");
    let (_server, said) = open(rig, "/wrapped");
    assert!(said.contains(", 0 references"), "{said}");
}

/// What stands for a box, a round button or a file that is not laid out has its
/// reference, and says how that stands. So has a picture to press.
fn labels(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/labels");
    let page = rig.web(&["read"], None);
    for want in [" Choose a file]", " radio Keep it: true]", " radio Make it clear: false]", " check Accept the terms: false]", " field Name]", " (icon: close)]", " (icon: search)]"] {
        assert!(page.contains(want), "{want:?} in {page}");
    }
    assert!(page.contains("Not today") && !page.contains(" Not today]") && said.contains(", 8 references"), "{said}\n{page}");
    assert_eq!(rig.web(&["read"], None), page);
    let id = |name: &str| page[..page.find(name).unwrap()].rsplit('[').next().unwrap().split(' ').next().unwrap().to_string();
    rig.web(&["click", &id(" radio Make it clear")], None);
    shows(rig, "background clear");
    let page = rig.web(&["read"], None);
    assert!(page.contains(" radio Keep it: false]") && page.contains(" radio Make it clear: true]"), "{page}");
    rig.web(&["type", &id(" radio Keep it"), "true"], None);
    shows(rig, "background kept");
    rig.web(&["type", &id(" check Accept"), "true"], None);
    shows(rig, "terms true");
    rig.web(&["click", &id(" check Accept")], None);
    shows(rig, "terms false");
    rig.web(&["click", &id(" (icon: close)")], None);
    shows(rig, "closed");
    let file = rig.file("ảnh.png");
    std::fs::write(&file, "1234567").unwrap();
    does(rig, &["click", &id(" Choose a file"), "--file", file.to_str().unwrap()]);
    shows(rig, "got ảnh.png");
}

/// Nothing is done to a page any more once the person took it over, though the
/// mouse was on its way.
fn taken_over(rig: &mut dyn Drives) {
    let (server, said) = open(rig, "/busy");
    let said = rig.taken_over(&["click", &mark(&said, "Pay")], &|| server.times("GET", "/moved") > 0);
    assert!(said.starts_with("paused  "), "{said}");
    assert_eq!(server.times("GET", "/clicked"), 0);
}

/// A form in Vietnamese, in steps, with what is wrong with it.
fn steps(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/steps");
    let next = mark(&said, "Tiếp tục");
    rig.web(&["click", &next, "--until-text", "Vui lòng nhập đủ"], None);
    rig.web(&["type", &mark(&said, "Họ và tên"), "Nguyễn Thị Ánh"], None);
    let day = mark(&said, "Ngày sinh");
    assert!(rig.web(&["type", &day, "31/12/1990"], None).starts_with("error  a date field"));
    rig.web(&["type", &day, "1990-12-31"], None);
    let page = rig.web(&["click", &next, "--until-text", "Tỉnh", "--read"], None);
    let list = page.split(" select Tỉnh").next().unwrap().rsplit('[').next().unwrap().to_string();
    rig.web(&["type", &list, "Đà Nẵng"], None);
    rig.web(&["click", &next], None);
    shows(rig, "Nguyễn Thị Ánh|1990-12-31|Đà Nẵng");
}

/// The addresses a script makes are gone through as pages are.
fn routes(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/routes");
    let page = rig.web(&["click", &mark(&said, "Orders"), "--read"], None);
    let (before, _) = page.split_once(" Order one]").expect("waited for the data");
    let one = before.rsplit('[').next().unwrap().to_string();
    assert!(rig.web(&["click", &one, "--read"], None).contains("The first order"));
    assert!(rig.web(&["back", "--read"], None).contains(" Order one]"));
    assert!(rig.web(&["back", "--read"], None).contains("# Home"));
    assert!(rig.web(&["forward", "--read"], None).contains(" Order one]"));
}

/// A list that holds only what is in view is gone down.
fn list_in_view(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/list");
    let first = mark(&said, "Call 5");
    let page = rig.web(&["scroll", "bottom", &first, "--read"], None);
    let (before, _) = page.split_once(" Call 999]").expect("the last row");
    let last = before.rsplit('[').next().unwrap().to_string();
    rig.web(&["click", &last], None);
    shows(rig, "called 999");
    assert!(rig.web(&["click", &first], None).starts_with("stale-ref"));
}

/// Files go to a page and come from it.
fn files(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/files");
    let (one, two) = (rig.file("ảnh.png"), rig.file("two.txt"));
    std::fs::write(&one, "1234567").unwrap();
    std::fs::write(&two, "hello").unwrap();
    does(rig, &["click", &mark(&said, "Choose"), "--file", one.to_str().unwrap(), "--file", two.to_str().unwrap()]);
    shows(rig, "ảnh.png 7,two.txt 5");
    let mut said = does(rig, &["click", &mark(&said, "Report")]);
    if let Some((_, rest)) = said.split_once("nyx web wait ") {
        let prompt = rest.split_whitespace().next().unwrap().to_string();
        said = rig.web(&["wait", &prompt], None);
    }
    let file = said.strip_prefix("ok  saved ").unwrap_or_else(|| panic!("{said}"));
    assert_eq!(std::fs::read_to_string(file.lines().next().unwrap()).unwrap(), "a,b\n");
}

/// A window the page opens takes the place of the page.
fn windows(rig: &mut dyn Drives) {
    for name in ["Named", "Small", "Late"] {
        let (_server, said) = open(rig, "/windows");
        assert!(rig.web(&["click", &mark(&said, name), "--read"], None).contains("# Sent"), "{name}");
        assert!(rig.web(&["back", "--read"], None).contains(" Named]"), "{name}");
    }
}

/// What the agent was told is one thing is not pressed once it is another.
fn other_row(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/rows");
    rig.web(&["click", &mark(&said, "Refresh")], None);
    let said = rig.web(&["click", &mark(&said, "Delete Order 3")], None);
    let page = rig.web(&["read"], None);
    assert!(!page.contains("deleted Order 2"), "{said}\n{page}");
}

/// The days of a calendar and the rows of a list can be pressed.
fn days(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/days");
    let missing: Vec<&str> = ["14", "15", "Mail of Anna"].into_iter().filter(|n| !said.contains(&format!("  {n}"))).collect();
    assert!(missing.is_empty(), "no reference for {missing:?}: {said}");
    rig.web(&["click", &mark(&said, "14")], None);
    shows(rig, "day 14");
}

/// What typing asked the server for is there, or said not to be yet.
fn slow_suggestions(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/suggestions");
    let said = rig.web(&["type", &mark(&said, "City"), "Ha", "--read"], None);
    assert!(said.contains(" Hanoi]") || said.contains("note  "), "{said}");
}

/// Letters and their accents apart are the same words.
fn accents(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/accents");
    let chose = rig.web(&["type", &mark(&said, "City"), "Huế"], None);
    let book = rig.web(&["click", &mark(&said, "Book"), "--until-text", "Đã đặt"], Some(Duration::from_secs(3)));
    assert!(chose.starts_with("ok") && book.starts_with("ok"), "{chose}\n{book}");
}

/// A popover that opened is a change.
fn popover(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/popover");
    let said = rig.web(&["click", &mark(&said, "Info"), "--read"], None);
    assert!(said.contains("All about it") && !said.contains("nothing on the page changed"), "{said}");
}

/// A window that is opened empty and filled after that is followed, or told of.
fn empty_window(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/windows");
    let mut said = rig.web(&["click", &mark(&said, "Empty"), "--read"], None);
    said += &rig.web(&["wait", "--text", "never there"], Some(Duration::from_secs(4)));
    said += &rig.web(&["status"], None);
    assert!(said.contains("# Sent") || said.contains("window, which NyX"), "{said}");
}

/// Several of a list, one of which has a comma.
fn commas(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/commas");
    let likes = mark(&said, "Likes");
    rig.web(&["type", &likes, "Travel, food"], None);
    shows(rig, "Travel, food");
    rig.web(&["type", &likes, "Books, Travel, food"], None);
    shows(rig, "Books|Travel, food");
}

/// A row that is another order now is not acted on, and the reply says so.
fn used_again(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/again");
    let page = rig.web(&["read"], None);
    let of = |order: &str, what: &str| {
        let line = page.lines().find(|l| l.starts_with(&format!("{order} |"))).unwrap_or_else(|| panic!("no {order} in {page}"));
        line.split(" | ").find(|c| c.contains(what)).and_then(|c| c[1..].split(' ').next()).unwrap().to_string()
    };
    let named = |name: &str| page.split('[').find(|m| m.contains(&format!(" {name}]"))).and_then(|m| m.split(' ').next()).unwrap().to_string();
    let (delete, note, later) = (of("Order 3", "Delete"), of("Order 3", "Note"), named("Later orders"));
    // One that is read again by its words only is no news of the others.
    rig.web(&["click", &later, "--find", "Later orders"], None);
    for words in [&["click", &delete][..], &["type", &note, "x"], &["press", "Space", &delete], &["press", "Down", &note]] {
        let said = rig.web(words, None);
        assert!(said.starts_with("stale-ref  ") && said.contains("in “Order 3”") && said.contains("in “Order 13” now; read it again"), "{words:?}: {said}");
    }
    shows(rig, "nothing");
    // That told what they are now.
    let said = rig.web(&["click", &delete], None);
    assert!(said.contains(&format!("clicked {delete} “Delete”")), "{said}");
    shows(rig, "deleted 13");
    rig.web(&["click", &named("First orders")], None);
    assert!(rig.web(&["click", &delete], None).starts_with("stale-ref"));
    // Back as it was told, it is the same again.
    rig.web(&["click", &later], None);
    assert!(rig.web(&["type", &note, "x"], None).starts_with("ok"));
    shows(rig, "noted 13");
}

/// What the mouse turns into another thing as it comes is not pressed.
fn under_the_mouse(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/mouse");
    let said = rig.web(&["click", &mark(&said, "Delete")], None);
    assert!(said.starts_with("stale-ref  ") && said.contains("“Order 1”") && said.contains("“Order 9” now"), "{said}");
    shows(rig, "nothing");
}

/// What only counts on, or tells the time, stays what it was.
fn same_thing(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/ticks");
    let all = |name: &str| said.lines().filter(|l| l.ends_with(&format!("  {name}"))).map(|l| l.split_whitespace().next().unwrap().to_string()).collect::<Vec<_>>();
    let tick = mark(&said, "Tick");
    let presses = [(mark(&said, "Cart (2)"), "cart"), (mark(&said, "Like 5"), "likes"), (all("Follow")[0].clone(), "Anna"), (all("Follow")[1].clone(), "Bob"), (all("Buy")[0].clone(), "BTC"), (all("Buy")[1].clone(), "ETH")];
    for (it, what) in presses {
        rig.web(&["click", &tick], None);
        let said = rig.web(&["click", &it, "--read"], None);
        assert!(said.contains(&format!("pressed {what}")), "{what}: {said}");
        rig.web(&["click", &tick], None);
        assert!(rig.web(&["click", &it], None).starts_with("ok"), "{what}");
    }
    for field in ["City", "Short note 0/50", "Email"] {
        let it = mark(&said, field);
        for _ in 0..2 {
            assert!(rig.web(&["type", &it, "Hanoi"], None).starts_with("ok"), "{field}");
            rig.web(&["click", &tick], None);
        }
    }
}

/// A box or a list that the page sets back is not said to be as it was asked.
fn set_back(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/back");
    let terms = rig.web(&["type", &mark(&said, "Terms"), "true"], None);
    assert!(terms.starts_with("ok") && terms.contains("note  it is false now"), "{terms}");
    assert_eq!(rig.web(&["type", &mark(&said, "News"), "true"], None), "ok");
    let size = rig.web(&["type", &mark(&said, "Size"), "L"], None);
    assert!(size.contains("note  the list holds “S” now"), "{size}");
}

/// A search that starts once nobody typed for a while is waited for, by what
/// shows the page only.
fn debounced(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/debounced");
    let city = mark(&said, "City");
    let began = std::time::Instant::now();
    assert_eq!(rig.web(&["type", &city, "H"], None), "ok");
    assert!(began.elapsed() < Duration::from_millis(500), "{:?}", began.elapsed());
    let read = rig.web(&["type", &city, "Ha", "--read"], None);
    assert!(read.contains(" Hanoi]"), "{read}");
    let none = rig.web(&["type", &mark(&said, "Name"), "Anna", "--read"], None);
    assert!(none.contains("note  nothing else on the page changed yet, and this step started no load"), "{none}");
}

/// What an element is said to be, such as open, is a change of the page too.
fn states(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/states");
    let said = rig.web(&["click", &mark(&said, "Fold")], None);
    assert!(said.contains("note  not settled"), "{said}");
}

/// The number of the button beside `text` in what `read` gave.
fn beside(page: &str, text: &str) -> String {
    let at = page.find(text).unwrap_or_else(|| panic!("no {text:?} in {page}"));
    let mark = &page[at + page[at..].find("[e").unwrap() + 1..];
    mark[..mark.find([' ', ']']).unwrap()].into()
}

/// Files that differ in the number of the copy only are different files.
fn copies(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/copies");
    let page = rig.web(&["read"], None);
    let (one, two) = (beside(&page, "report (1).pdf"), beside(&page, "report (2).pdf"));
    assert!(does(rig, &["click", &one]).starts_with("ok"));
    let said = rig.web(&["click", &two], None);
    assert!(said.starts_with("stale-ref  ") && said.contains("in “report (2).pdf”") && said.contains("in “report (3).pdf” now"), "{said}");
    shows(rig, "deleted report (1).pdf");
}

/// A day of another month is another day, whatever stands in its week.
fn month(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/month");
    let page = rig.web(&["read"], None);
    let of = |name: &str| page.split("[e").find(|m| m.contains(&format!(" {name}]"))).map(|m| format!("e{}", m.split(' ').next().unwrap())).unwrap();
    let (day, next) = (of("15"), of("Next month"));
    assert!(rig.web(&["click", &next], None).starts_with("ok"));
    let said = rig.web(&["click", &day], None);
    assert!(said.starts_with("stale-ref  ") && said.contains("was “15”") && said.contains("is “12”"), "{said}");
    shows(rig, "nothing");
}

/// Prices, countdowns and those who look on change all the time.
fn live(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/live");
    let page = rig.web(&["read"], None);
    for (text, what) in [("Bitcoin", "Bitcoin"), ("Anna", "Anna"), ("Bid now", "Bid"), ("Buy at", "Buy"), ("AAPL", "AAPL"), ("Ends in", "Buy"), ("BTC 6", "Sell"), ("ETH", "Sell")] {
        let own = page.split("[e").find(|m| m.contains(&format!(" {text}"))).filter(|_| !matches!(text, "Ends in" | "BTC 6" | "ETH"));
        let it = match own {
            Some(mark) => format!("e{}", mark.split(' ').next().unwrap()),
            None => beside(&page, if text == "BTC 6" { "- BTC 6" } else { text }),
        };
        for _ in 0..2 {
            let said = rig.web(&["click", &it, "--until-text", &format!("pressed {what}")], None);
            assert!(said.starts_with("ok"), "{text}: {said}");
        }
    }
}

/// A number that tells which one it is does not only count on.
fn numbered(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/numbered");
    let page = rig.web(&["read"], None);
    let all = [mark(&said, "Delete Order 4"), mark(&said, "Remove photo (1).jpg"), beside(&page, "Version 1.2"), beside(&page, "Version 1.3")];
    rig.web(&["click", &mark(&said, "Later")], None);
    for it in all {
        let said = rig.web(&["click", &it], None);
        assert!(said.starts_with("stale-ref  "), "{said}");
    }
    shows(rig, "nothing");
}

/// What changed tells what a button is for now, though its own line is as it was.
fn question(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/question");
    let page = rig.web(&["read"], None);
    let next = beside(&page, "Question 1");
    for n in 2..5 {
        let said = rig.web(&["click", &next, "--changes"], None);
        assert!(said.starts_with("ok") && said.contains(&format!("+ Question {n} of 9")), "{said}");
    }
    // One that nobody told of.
    rig.web(&["click", &next], None);
    assert!(rig.web(&["click", &next], None).starts_with("stale-ref  "));
    assert!(rig.web(&["read", "--changes"], None).contains("+ Question 5 of 9"));
    assert!(rig.web(&["click", &next], None).starts_with("ok"));
}

/// What was set was set, though the page went to another for it.
fn typed_away(rig: &mut dyn Drives) {
    for (name, value) in [("Shop", "B"), ("Stock", "true")] {
        let (_server, said) = open(rig, "/typed-away");
        let said = does(rig, &["type", &mark(&said, name), value, "--read"]);
        // WebKit sends no form for a box, as the person was not asked about it.
        let kept = name == "Stock" && said.contains("so it was not sent");
        assert!(kept || (said.starts_with("ok") && said.contains("# Sent")), "{name}: {said}");
    }
}

/// A field for one digit takes it at the key and goes on to the next.
fn code(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/code");
    for (name, digit) in [("One", "4"), ("Two", "0"), ("Three", "7")] {
        assert_eq!(rig.web(&["type", &mark(&said, name), digit], None), "ok", "{name}");
    }
    rig.web(&["click", &mark(&said, "Check")], None);
    shows(rig, "code 407");
}

/// A PDF file is not taken for an empty page.
fn pdf(rig: &mut dyn Drives) {
    let (_server, said) = open(rig, "/invoice.pdf");
    let page = rig.web(&["read"], None);
    assert!(said.contains("note  this is a PDF file") && page.contains("note  this is a PDF file"), "{said}\n{page}");
}

/// A frame has the address it says, and what is clicked in it is not told of
/// as if it did nothing.
fn frames(rig: &mut dyn Drives) {
    let (_server, _) = open(rig, "/frames");
    let page = rig.web(&["read"], None);
    assert!(page.contains("(a page inside this one, not read)") && page.contains("/inner)") && !page.contains("/frames)"), "{page}");
    let said = rig.web(&["click", "--at", "60,40"], None);
    assert!(said.starts_with("ok") && !said.contains("changed yet"), "{said}");
}
