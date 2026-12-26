//! A site with accounts, and pages that keep something in every place a page
//! has for it, for the tests of what one page sees of another's (see `Store`).

use super::testsite::{Drives, Request, Server, html};

/// Keeps the name given with `?keep=`, when there is one, in each place; and
/// then says what is in them.
const KEEPS: &str = r#"<h1>Places</h1><p id=out>looking</p><script src=/cached.js></script><script>
const name = new URLSearchParams(location.search).get('keep');
const done = (r) => new Promise((good, bad) => { r.onsuccess = () => good(r.result); r.onerror = () => bad(r.error); });
const kept = async (how) => {
  const open = indexedDB.open('site', 1); open.onupgradeneeded = () => open.result.createObjectStore('kept');
  return (await done(open)).transaction('kept', how).objectStore('kept');
};
(async () => {
  let says = '';
  const at = async (what, keep, see) => {
    try { if (name) await keep(); says += `${what}=${(await see()) || 'nothing'}, `; } catch (e) { says += `${what} failed: ${e}, `; }
  };
  await at('cookie', () => { document.cookie = `who=${name}; max-age=86400; path=/`; }, () => /who=(\w+)/.exec(document.cookie)?.[1]);
  await at('local', () => localStorage.setItem('who', name), () => localStorage.getItem('who'));
  await at('session', () => sessionStorage.setItem('who', name), () => sessionStorage.getItem('who'));
  await at('indexed', async () => done((await kept('readwrite')).put(name, 'who')), async () => done((await kept('readonly')).get('who')));
  await at('cache', async () => (await caches.open('site')).put('/who', new Response(name)), async () => (await caches.match('/who'))?.text());
  if (navigator.serviceWorker) await at('worker', () => navigator.serviceWorker.register('/worker.js'), async () => (await navigator.serviceWorker.getRegistrations()).length ? 'some' : '');
  out.textContent = says + 'all looked at';
})();
</script>"#;

pub fn site(r: &Request, _port: u16) -> (String, String) {
    let who = r.cookie.split("; ").find_map(|c| c.strip_prefix("sid="));
    match r.path.split('?').next().unwrap_or_default() {
        "/login" if r.method == "POST" => {
            let name = r.body.split('&').find_map(|f| f.strip_prefix("user=")).unwrap_or_default();
            (format!("303 See Other\r\nLocation: /account\r\nSet-Cookie: sid={name}; Max-Age=86400; Path=/; HttpOnly"), String::new())
        }
        "/login" => html("<form method=post action=/login><input name=user aria-label=User><button>Sign in</button></form>"),
        "/account" => html(&who.map_or("Nobody is signed in".into(), |who| format!("Signed in as {who}"))),
        "/places" => html(KEEPS),
        "/pays" => html("<button onclick=\"out.textContent = confirm('Pay now?') ? 'Paid' : 'Not paid'\">Pay</button><p id=out></p>"),
        "/cached.js" => ("200 OK\r\nContent-Type: text/javascript\r\nCache-Control: max-age=86400".into(), "/* kept for a day */".into()),
        "/worker.js" => ("200 OK\r\nContent-Type: text/javascript".into(), "/* does nothing */".into()),
        "/locked" if r.pass.is_empty() => ("401 Unauthorized\r\nContent-Type: text/html\r\nWWW-Authenticate: Basic realm=\"locked\"".into(), "<h1>Locked</h1>".into()),
        "/locked" => html("<h1>Unlocked</h1>"),
        _ => html("Shop"),
    }
}

/// The reference that the page's text has for the control `name`: `e4`.
pub fn control(text: &str, name: &str) -> String {
    let end = text.find(&format!(" {name}")).unwrap_or_else(|| panic!("no {name} in {text}"));
    text[..end].rsplit('[').next().unwrap().split(' ').next().unwrap().to_string()
}

/// Signs in with the form, as a person's own rules of the engine have it: where
/// they are asked they allow it.
pub fn sign_in(rig: &mut impl Drives, server: &Server, name: &str) {
    rig.web(&["open", &server.url("/login")], None);
    let read = rig.web(&["read"], None);
    rig.web(&["type", &control(&read, "User"), name], None);
    rig.web(&["click", &control(&read, "Sign in")], None);
    if rig.allows() {
        rig.web(&["wait"], None);
    }
    assert_eq!(account(rig, server), format!("Signed in as {name}"));
}

/// Who the site takes the page for.
pub fn account(rig: &mut impl Drives, server: &Server) -> String {
    rig.web(&["open", &server.url("/account")], None);
    let read = rig.web(&["read"], None);
    read.lines().map(str::trim).find(|l| l.starts_with("Signed in as") || l.starts_with("Nobody")).unwrap_or(&read).to_string()
}

/// What is in each place, after `keep` was put there.
pub fn places(rig: &mut impl Drives, server: &Server, keep: Option<&str>) -> String {
    rig.web(&["open", &server.url(&keep.map_or("/places".into(), |name| format!("/places?keep={name}")))], None);
    let read = rig.web(&["wait", "--text", "all looked at"], None);
    assert!(read.starts_with("ok"), "{read}");
    let read = rig.web(&["read"], None);
    read.lines().find(|l| l.contains("all looked at")).unwrap().trim().to_string()
}

/// The same of a page nothing was kept for.
pub fn is_bare(places: &str) -> bool {
    places.contains("cookie=nothing") && places.matches("=nothing").count() == places.matches('=').count() && !places.contains("failed")
}
