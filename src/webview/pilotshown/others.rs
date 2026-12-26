//! An element that the page has for something else now is not the one that was
//! picked.

use super::*;

fn page(r: &Request, _port: u16) -> (String, String) {
    let body = match r.path.as_str() {
        // Twelve rows that stand for as many as there are.
        "/orders" => {
            r#"<style>.row{position:absolute;left:0;width:380px;height:30px;background:#eef}</style>
            <div class=at id=roll style="left:40px;top:40px;width:400px;height:300px;overflow:auto"><div id=all style="height:20000px;position:relative"></div></div><script>
            const rows = [...Array(12)].map((_, i) => {
                const row = document.createElement('div');
                [row.className, row.id] = ['row', `row${i}`];
                row.setAttribute('role', 'listitem');
                row.innerHTML = `<span id=said${i}></span> <button id=open${i} style="position:absolute;left:200px;top:2px;width:80px;height:26px">Open</button>`;
                return all.appendChild(row);
            });
            const lay = () => {
                const from = Math.floor(roll.scrollTop / 30);
                for (let n = from; n < from + 12; n++) {
                    rows[n % 12].style.top = `${n * 30}px`;
                    rows[n % 12].firstChild.textContent = `Order ${n + 1}`;
                }
            };
            roll.addEventListener('scroll', lay);
            lay();</script>"#
        }
        "/names" => {
            r#"<button class=at id=one style="left:40px;top:40px;width:160px;height:40px">Pay now<i id=more style="display:none"> with a card</i></button>
            <label class=at style="left:40px;top:100px"><span id=says>Street</span> <input id=field style="width:200px;height:30px"></label>
            <button class=at id=icon aria-label="Archive" style="left:40px;top:160px;width:40px;height:40px"></button>
            <div class=at id=tile style="left:40px;top:220px;width:80px;height:40px;background:#dde">Tile</div>
            <div class=at id=other style="left:300px;top:220px;width:80px;height:40px;background:#dde">Other</div>
            <style>.pic{width:80px;height:40px;background:#cdd}</style>
            <img class="at pic" id=photo alt=Shoe src="/one.png" style="left:40px;top:280px">
            <img class="at pic" id=wide src="/one.png" srcset="/one.png 1x, /two.png 2x" style="left:160px;top:280px">
            <picture><source id=kind srcset="/one.webp" type="image/webp"><img class="at pic" id=framed alt=Shoe src="/one.png" style="left:280px;top:280px"></picture>
            <a class=at id=thumb href="/one" style="left:400px;top:280px"><img class=pic id=inner src="/one.png"></a>
            <a class=at id=double href="/one" style="left:520px;top:280px;width:80px;height:40px"><img class="at pic" id=soft src="/one.png" style="left:0;top:0"><img class="at pic" id=sharp src="/two.png" style="left:0;top:0"></a>
            <div class=at id=shoe style="left:40px;top:340px;width:300px;height:80px;background:#dde"><img class=pic id=worn src="/one.png"> A shoe</div>"#
        }
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

/// A list that has its rows for others once it is scrolled: what was picked is
/// gone, and nothing is said of the one that is there now.
pub fn reused(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/orders");
    for (at, what) in [("#row3", "the row"), ("#said3", "its words"), ("#open3", "a button in it, called as in each")] {
        desk.js("roll.scrollTop = 0");
        desk.settle();
        let [x, y, w, h] = desk.at(at, 1.0);
        let target = desk.pick_at(at, if at == "#row3" { x + w - 20.0 } else { x + w / 2.0 }, y + h / 2.0);
        assert!(target.excerpt.text.contains(if at == "#open3" { "Open" } else { "Order 4" }), "{what}: {}", target.excerpt.text);
        desk.moves(900.0, 650.0);
        let (_, refs) = desk.give();
        assert!(desk.points(&refs[0], "This one"));
        // A little way it is the same one still.
        desk.js("roll.scrollTop = 60");
        desk.until("it is followed", |desk| desk.shown(Slot::A).is_some_and(|now| now[1] < y - 50.0));
        desk.is_on(Slot::A, at, 1.0);
        assert!(desk.points(&refs[0], "Still this one"));
        // And then it is another, which shows.
        desk.js("roll.scrollTop = 300");
        desk.until(what, |desk| desk.is_gone(Slot::A));
        desk.settle();
        assert_eq!(desk.js("said3.textContent"), "Order 16");
        let [_, top, ..] = desk.at(at, 1.0);
        assert!((40.0..340.0).contains(&top), "{what} is in view, at {top}");
        assert!(desk.drawing().is_empty(), "{what}: nothing is drawn at the other one");
        assert!(!desk.points(&refs[0], "Too late"), "{what}: its reference ended");
        // It does not come back when the row is what it was.
        desk.js("roll.scrollTop = 0");
        desk.settle();
        assert_eq!(desk.js("said3.textContent"), "Order 4");
        assert!(desk.is_gone(Slot::A) && desk.drawing().is_empty(), "{what}");
        desk.close();
        desk.open();
        desk.settle();
    }
}

/// An element that says something else than what was picked is another one; one
/// that only looks otherwise is not.
pub fn renamed(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/names");
    for (at, same, other) in [
        ("#one", "more.style.display = 'inline', one.style.background = 'red', one.className = 'on'", "one.firstChild.data = 'Pay later'"),
        ("#field", "field.value = 'Main', field.placeholder = 'Where', field.disabled = true", "says.textContent = 'Town'"),
        ("#icon", "icon.title = 'With a hint', icon.disabled = true", "icon.setAttribute('aria-label', 'Delete')"),
        ("#tile", "tile.title = 'With a hint', tile.dataset.on = 'yes'", "tile.setAttribute('role', 'tab')"),
        ("#other", "other.append(''), other.normalize()", "other.replaceChildren('Another')"),
        // A picture is the same one with another address, as under the pointer or
        // once it is in view, and another one in another element.
        ("#photo", "photo.title = 'With a hint', photo.style.opacity = 0.8, photo.src = '/two.png'", "photo.replaceWith(photo.cloneNode())"),
        ("#photo", "photo.removeAttribute('src')", "photo.alt = 'Boot'"),
        ("#wide", "wide.sizes = '80px', wide.loading = 'lazy', wide.srcset = '/three.png 1x, /four.png 2x'", "wide.replaceWith(wide.cloneNode())"),
        ("#framed", "framed.title = 'With a hint', kind.srcset = '/two.webp', framed.src = '/two.png'", "framed.replaceWith(framed.cloneNode())"),
        ("#thumb", "inner.className = 'pic on', inner.src = '/two.png'", "inner.replaceWith(inner.cloneNode())"),
        // What is there until the picture is loaded can go.
        ("#double", "soft.remove()", "sharp.replaceWith(sharp.cloneNode())"),
        // A tile that is used for another thing leads elsewhere too.
        ("#thumb", "thumb.href = '/one#here'", "thumb.href = '/two', inner.src = '/four.png'"),
        // The words tell what this is, and its picture may come late.
        ("#shoe", "worn.src = '/two.png'", "shoe.lastChild.data = 'A boot'"),
    ] {
        desk.pick(at);
        desk.moves(900.0, 650.0);
        desk.js(same);
        desk.settle();
        assert!(!desk.is_gone(Slot::A), "{at} is the same");
        desk.is_on(Slot::A, at, 1.0);
        desk.js(other);
        desk.until("it is another one", |desk| desk.is_gone(Slot::A));
        desk.pilot.remove(Slot::A);
        desk.settle();
    }
}
