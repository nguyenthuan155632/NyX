//! What a page has in an element and shows nobody is no part of what is shared
//! of it, in its text or in what it is called.

use super::*;

fn page(r: &Request, _port: u16) -> (String, String) {
    let body = match r.path.as_str() {
        // All that nobody sees is a "hunter".
        "/unseen" => {
            r##"<style>.b{width:300px;height:50px;background:#eef}.only{position:absolute;width:1px;height:1px;overflow:hidden}</style>
            <div class="at b" id=folded style="left:40px;top:20px">Read <details><summary>Terms</summary>hunter1x <b title=hunter2x>hunter3x</b></details></div>
            <div class="at b" id=bare style="left:40px;top:80px"><details style="margin-left:60px"><summary style="width:20px"></summary><i title=hunter4x>hunter5x</i></details></div>
            <div class="at b" id=later style="left:40px;top:140px">Now <div style="content-visibility:hidden">hunter6x <b>hunter7x</b></div></div>
            <div class="at b" id=low style="left:40px;top:200px">More <div style="height:0;overflow:hidden">hunter8x <b>hunter9x</b></div></div>
            <div class="at b" id=narrow style="left:40px;top:260px">Menu <div style="width:0;height:20px;overflow:hidden">hunter10x</div></div>
            <div class="at b" id=off style="left:40px;top:320px">Here <span style="position:absolute;left:-9999px">hunter11x</span><span style="position:fixed;top:-9999px;left:0">hunter12x</span><span style="position:fixed;top:-40px;left:0">hunter20x</span></div>
            <div class="at b" id=small style="left:40px;top:380px">Big <span style="font-size:0">hunter13x</span></div>
            <div class="at b" id=clear style="left:40px;top:440px">Ink <span style="color:transparent">hunter14x <b>hunter15x</b></span><span style="-webkit-text-fill-color:rgba(9,9,9,0)">hunter16x</span></div>
            <div class="at b" id=faint style="left:40px;top:500px">Bold <span style="opacity:0">hunter17x</span></div>
            <div class="at b" id=alone style="left:40px;top:560px"><span style="color:transparent">hunter18x</span></div>
            <p class="at b" id=text style="left:40px;top:620px;width:500px">Words of the page, <span style="color:transparent">hunter19x</span> and more of them.</p>
            <button class="at b" id=close style="left:400px;top:20px"><img alt="" width=20 height=20><span class=only>Close</span></button>
            <a class="at b" id=home href="/home" style="left:400px;top:80px;text-indent:-9999px;overflow:hidden">Home</a>
            <a class="at b" id=mail href="/mail" style="left:400px;top:140px;font-size:0"><i>Mail</i></a>
            <h2 class="at b" id=shiny style="left:400px;top:200px;background:linear-gradient(red,blue);-webkit-background-clip:text;background-clip:text;color:transparent">Shiny <b>words</b></h2>
            <div class="at b" id=back style="left:400px;top:260px;font-size:0;color:transparent"><span style="font-size:15px;color:#000">Back again</span></div>
            <div class="at b" id=lines style="left:400px;top:320px;color:transparent;-webkit-text-stroke:1px #000">Outlined</div>
            <details class="at b" id=open open style="left:400px;top:380px"><summary>Opened</summary>and read</details>
            <div class="at b" id=over style="left:400px;top:440px"><div style="height:0">Runs over</div></div>
            <div class=at id=roll style="left:400px;top:500px;width:300px;height:100px;overflow:auto;background:#eef"><div id=list style="padding-left:40px"><p>First of all</p><div style="height:2000px"></div><p>Last of all</p></div></div>
            <div class="at b" id=wide style="left:400px;top:620px;overflow:hidden">Wide <span style="position:absolute;left:-900px">hunter21x</span><div style="width:2000px">and long</div></div>
            <div class="at b" id=turned dir=rtl style="left:740px;top:20px;width:240px;overflow:hidden"><div style="position:relative;width:3000px;height:20px"><span style="position:absolute;left:0">Far on</span>Near</div></div>
            <div style="height:1500px"></div>"##
        }
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

pub fn unseen(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/unseen");
    let origin = site(&mut desk);
    // What is scrolled away in a box can be scrolled back. What stays above the page
    // however that is scrolled cannot.
    desk.js("roll.scrollTop = 5000");
    desk.js("scrollTo(0, 40)");
    desk.settle();
    let mut told = Vec::new();
    for (name, label, text) in [
        ("#folded", "div “Read Terms”", "Read\nTerms"),
        ("#bare", "div", ""),
        ("#later", "div “Now”", "Now"),
        ("#low", "div “More”", "More"),
        ("#narrow", "div “Menu”", "Menu"),
        ("#off", "div “Here”", "Here"),
        ("#small", "div “Big”", "Big"),
        ("#clear", "div “Ink”", "Ink"),
        ("#faint", "div “Bold”", "Bold"),
        ("#alone", "div", ""),
        ("#text", "paragraph “Words of the page, and more of them.”", "Words of the page, and more of them."),
        // What is there to be pressed is called what it is for who has the page
        // read to them.
        ("#close", "button “Close”", ""),
        ("#home", "link “Home”", ""),
        ("#mail", "link “Mail”", ""),
        // These are seen.
        ("#shiny", "heading “Shiny words”", "Shiny words"),
        ("#back", "div “Back again”", "Back again"),
        ("#lines", "div “Outlined”", "Outlined"),
        ("#open", "group “Opened and read”", "Opened\nand read"),
        ("#over", "div “Runs over”", "Runs over"),
        ("#list", "div “First of all Last of all”", "First of all\nLast of all"),
        ("#wide", "div “Wide and long”", "Wide\nand long"),
        ("#turned", "div “Far on Near”", "Far on\nNear"),
    ] {
        // Below the words, where that is the element itself.
        let [x, y, _, h] = desk.at(name, 1.0);
        let (x, y) = if name == "#list" { let [x, y, ..] = desk.at("#roll", 1.0); (x + 10.0, y + 50.0) } else { (x + 3.0, y + h - 3.0) };
        let target = desk.pick_at(name, x, y);
        let all = shared(&[&target]);
        if target.label != format!("{label} · {origin}") || target.excerpt.text != text || target.excerpt.withheld.is_some() || format!("{target:?}").contains("hunter") {
            told.push(format!("{name}: {all}"));
        }
        desk.pilot.remove(Slot::A);
        desk.settle();
    }
    assert_eq!(log(&mut desk), "");
    // Nor of a selection that goes over it.
    desk.js("getSelection().setBaseAndExtent(text.firstChild, 9, text.lastChild, 9)");
    desk.settle();
    let [x, y, ..] = desk.at("#text", 1.0);
    let target = desk.pick_at("a selection", x + 90.0, y + 10.0);
    assert_eq!(target.excerpt.text, "the page, and more");
    assert!(told.is_empty(), "{}", told.join("\n"));
    assert!(!desk.heard.contains("hunter"), "{}", desk.heard);
}
