//! The pages of the comparison. What a picture is looked at for has a name
//! (`data-t`), and what was done stands in the page or in its address, so that
//! it can be checked whichever way it came about.

use std::time::Duration;

use crate::webview::testsite::{Request, html};

/// As long as a server not far away takes for a page.
const AWAY: Duration = Duration::from_millis(100);
/// How long the late result takes.
const LATE: Duration = Duration::from_millis(2500);

pub const ORDER: &str = "8847";
pub const FACT: &str = "31 months";
pub const TOTAL: &str = "Total revenue: $12,480.50";
/// The point of the drawn button in its canvas.
pub const DRAWN: (f64, f64) = (460.0, 250.0);
/// What the form is filled in with: the field's name, its label, the value.
pub const FIELDS: [(&str, &str, &str); 6] = [
    ("name", "Full name", "Anna Berg"),
    ("email", "Email", "anna@example.test"),
    ("phone", "Phone", "090 123 4567"),
    ("company", "Company", "Berg Print"),
    ("city", "City", "Hanoi"),
    ("note", "Remarks", "Leave it at the desk"),
];
/// The same as the address of the last page has it.
pub const SENT: &str = "name=Anna+Berg&email=anna%40example.test&phone=090+123+4567&company=Berg+Print&city=Hanoi&note=Leave+it+at+the+desk&ship=express&agree=yes";
const COMPLEX: &str = include_str!("../../../crates/nyx-sight/testdata/complex.html");

const STYLE: &str = "<style>body{font:15px/1.5 Helvetica,sans-serif;margin:24px;color:#223}h1{font-size:24px;margin:0 0 12px}\
    label{display:block;margin:8px 0}input:not([type]),input[type=password]{width:320px;height:30px;font:inherit;display:block}\
    button{height:32px;font:inherit}table{border-collapse:collapse;width:900px}td,th{border-bottom:1px solid #ccd;padding:5px 10px;text-align:left}\
    nav{background:#eef;padding:16px;margin-bottom:24px}</style>";

fn page(body: &str) -> (String, String) {
    html(&format!("{STYLE}{body}"))
}

pub fn site(r: &Request, _port: u16) -> (String, String) {
    let (path, query) = r.path.split_once('?').unwrap_or((&r.path, ""));
    let moved = query.contains("l=2");
    let to = |to: String| (format!("303 See Other\r\nLocation: {to}"), String::new());
    std::thread::sleep(if path == "/count" { LATE } else { AWAY });
    match path {
        "/blank" => page("<h1>Nothing yet</h1>"),
        "/login" if r.method == "POST" => {
            let good = r.body.contains("anna%40example.test") && r.body.contains("open+sesame+77");
            if good { to(format!("/orders?{query}")) } else { page("<h1>Wrong password</h1>") }
        }
        "/login" => page(&login(query, moved)),
        "/orders" => page(&orders(moved)),
        "/pay" => to(format!("/paid/{}", r.body.trim_start_matches("id="))),
        path if path.starts_with("/paid/") => page(&format!("<h1 data-t=paid>Thank you</h1><p>Paid order {}</p>", &path[6..])),
        "/form" if r.method == "POST" => to(format!("/sent?{}", r.body)),
        "/form" => page(&form()),
        "/sent" => page("<h1 data-t=sent>Request received</h1><p>We answer within a day.</p>"),
        "/long" => page(&long()),
        "/late" => page(LATE_PAGE),
        "/count" => ("200 OK\r\nContent-Type: text/plain".into(), "3 results".into()),
        "/first" => page("<h1 data-t=first>Result one</h1>"),
        "/sparse" => page(&sparse(query)),
        "/canvas" => page(CANVAS),
        "/motion" => page(MOTION),
        // Told apart from outside: how often the form was sent.
        "/complex" => (String::new(), COMPLEX.replace("const bad = (id", "document.body.dataset.sent = 1 + +(document.body.dataset.sent || 0); const bad = (id")),
        _ => ("404 Not Found\r\nContent-Type: text/plain".into(), "nothing here".into()),
    }
}

fn login(query: &str, moved: bool) -> String {
    let form = format!(
        "<form method=post action='/login?{query}'><label>Email <input data-t=email name=email></label>\
         <label>Password <input data-t=password name=pw type=password></label><button data-t=signin>Sign in</button></form>"
    );
    if moved {
        format!("<nav><a href=/blank>Shop</a> <a href=/blank>Help</a></nav><div style='display:flex;gap:120px'><div style='width:420px'><h1>News</h1><p>The shop looks different from today on.</p></div><div><h1>Sign in</h1>{form}</div></div>")
    } else {
        format!("<h1>Sign in</h1>{form}")
    }
}

fn orders(moved: bool) -> String {
    let names = ["Sato", "Suzuki", "Tanaka", "Nguyen", "Garcia", "Kim", "Olsen", "Weber"];
    // Two orders came in since, on top.
    let first = if moved { 8839 } else { 8841 };
    let rows: String = (first..8853)
        .map(|n| {
            format!(
                "<tr><td>{n}<td>{}<td>{} EUR<td>open<td><form method=post action=/pay style='margin:0'><input type=hidden name=id value={n}><button data-t=pay{n}>Pay</button></form></tr>",
                names[n % 8], n % 97 * 3 + 20
            )
        })
        .collect();
    let above = if moved { "<nav><a href=/blank>Shop</a> <a href=/blank>Help</a></nav><p>Two new orders today.</p>" } else { "" };
    format!("{above}<h1>Orders</h1><table><tr><th>Order<th>Customer<th>Amount<th>State<th></tr>{rows}</table>")
}

fn form() -> String {
    let fields: String = FIELDS.iter().map(|(name, label, _)| format!("<label>{label} <input data-t={name} name={name}></label>")).collect();
    format!(
        "<h1>Ask for an offer</h1><form method=post action=/form>{fields}\
         <label><input type=radio data-t=standard name=ship value=standard> Standard delivery</label><label><input type=radio data-t=express name=ship value=express> Express delivery</label>\
         <label><input type=checkbox data-t=agree name=agree value=yes> I agree to the terms</label><button data-t=send>Send request</button></form>"
    )
}

/// A long text, with the fact about two thirds down.
fn long() -> String {
    let about = ["supply", "drain", "filter", "valve", "motor", "seal", "housing", "sensor"];
    let mut text = String::from("<h1>Handbook of pumps</h1>");
    for n in 0..180 {
        if n % 8 == 0 {
            text += &format!("<h2>Chapter {}</h2>", n / 8 + 1);
        }
        let (a, b) = (about[n % 8], about[(n * 3 + 1) % 8]);
        text += &format!(
            "<p style='max-width:720px'>Section {n} is about the {a}. Look at the {a} before each season and write down what was found, with the date and the name of who \
             looked. When the {b} runs warm, stop the pump, let it cool for an hour and check the {a} once more. A worn {a} is replaced as a whole; single parts are not sold.</p>"
        );
        if n == 120 {
            text += &format!("<p data-t=fact style='max-width:720px'>The pump K-7 comes with a warranty of {FACT}, counted from the day it was put in.</p>");
        }
    }
    text
}

const LATE_PAGE: &str = "<h1>Search</h1><button data-t=count onclick=\"out.textContent='Loading…';fetch('/count').then(r=>r.text()).then(t=>{out.textContent=t;\
    more.innerHTML='<button data-t=open onclick=&quot;location.href=\\'/first\\'&quot;>Open the first one</button>'})\">Count</button><p id=out>Nothing counted</p><div id=more></div>";

/// A board that stands still but for one cell at each press; with `turns` also
/// for a spinner that never stops, and with `shifts` with columns as wide as
/// their texts, which a longer one moves.
fn sparse(query: &str) -> String {
    let rows: String = (1..=18)
        .map(|r| format!("<tr><td>Press {r}<td>Hall {}{}<td>{} sheets</tr>", r % 3 + 1, (1..=3).map(|c| format!("<td id=c{r}x{c}>ready")).collect::<String>(), r * 731 % 5000))
        .collect();
    let turns = if query.contains("turns") {
        "<style>@keyframes t{to{transform:rotate(360deg)}}</style><div style='position:absolute;left:1180px;top:20px;width:32px;height:32px;border:5px solid #ddd;border-top-color:#06c;border-radius:50%;animation:t 1.1s linear infinite'></div>"
    } else {
        ""
    };
    let fixed = if query.contains("shifts") { "" } else { "<style>table{table-layout:fixed}</style>" };
    format!(
        "{turns}{fixed}<h1>Machines</h1><p><button data-t=next>Check the next one</button> <button data-t=same>Check the same again</button></p>\
         <table><tr><th>Machine<th>Place<th>Morning<th>Noon<th>Evening<th>Printed</tr>{rows}</table><script>\
         const at = ['c4x2', 'c11x1', 'c16x3', 'c7x3']; let n = 0;\
         document.querySelector('[data-t=next]').onclick = () => {{ const c = document.getElementById(at[n++ % 4]); c.textContent = 'jammed ' + n; c.style.background = '#fbb'; c.dataset.t = 'jam' + n; }};\
         document.querySelector('[data-t=same]').onclick = () => {{}};</script>"
    )
}

const CANVAS: &str = r##"<h1>Report</h1><canvas data-t=chart id=chart width=1280 height=640 style="width:640px;height:320px"></canvas><script>
    const x = chart.getContext('2d'); x.scale(2, 2);
    const draw = (says, colour) => { x.fillStyle = '#f4f6fa'; x.fillRect(0, 0, 640, 320); x.fillStyle = '#223'; x.font = '18px sans-serif'; x.fillText('Total revenue: $12,480.50', 20, 40);
      x.font = '14px sans-serif'; x.fillText('Prices include tax, see section 4.1', 20, 90);
      x.fillStyle = colour; x.fillRect(400, 230, 120, 40); x.fillStyle = '#fff'; x.font = '16px sans-serif'; x.fillText(says, 425, 256); };
    draw('Approve', '#06c');
    chart.onclick = (e) => { if (e.offsetX > 400 && e.offsetX < 520 && e.offsetY > 230 && e.offsetY < 270) { draw('Approved', '#174'); document.body.dataset.approved = 1 + +(document.body.dataset.approved || 0); } };
    </script>"##;

/// Moving things above a feed that gets a new entry on top every 1.2 s.
const MOTION: &str = r##"<style>@keyframes t{to{transform:translateX(900px)}}#bar{width:120px;height:14px;background:#6af;animation:t 3s linear infinite alternate}
    article{border:1px solid #ccd;padding:8px;margin:6px 0;width:600px;height:62px;box-sizing:border-box;display:flex;gap:24px;align-items:center}</style>
    <h1>Feed</h1><div id=bar></div><p id=clock></p><div id=feed></div><script>
    let n = 0;
    const add = (name) => { const a = document.createElement('article'); a.innerHTML = `<b>${name}</b><span>wrote entry ${++n}</span><button>Follow</button>`;
      const b = a.querySelector('button'); if (name === 'Mai Tran') b.dataset.t = 'follow'; else b.dataset.t = 'other' + n;
      b.onclick = () => { b.textContent = 'Following'; document.body.dataset.followed = (document.body.dataset.followed || '') + name; if (name === 'Mai Tran') b.dataset.t = 'following'; }; feed.prepend(a); };
    ['Lena Vogt', 'Mai Tran', 'Ola Lind'].forEach(add);
    const more = ['Tom Reed', 'Ines Prado', 'Jun Mori', 'Eva Klein']; setInterval(() => { if (n < 40) add(more[n % 4] + ' ' + n); }, 1200);
    setInterval(() => { clock.textContent = 'Now ' + (performance.now() / 1000).toFixed(1); }, 100);</script>"##;
