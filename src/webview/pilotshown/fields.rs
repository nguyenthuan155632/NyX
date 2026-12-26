//! What a person types into is a field, whatever a page makes it of: what is in
//! it is told no more than what an `input` holds.

use super::*;

fn page(r: &Request, _port: u16) -> (String, String) {
    let body = match r.path.as_str() {
        // All that is typed, or put there by who types, is a "hunter".
        "/typed" => {
            r##"<style>p{margin:0}.f{width:300px;height:44px;background:#eef}</style>
            <div class="at f" id=note contenteditable aria-label=Comment style="left:40px;top:20px"><p id=first>hunter1x</p>
            <p><b id=bold>hunter2x</b> and <a id=link href="/hunter3x" title=hunter4x>hunter5x</a> <span id=who contenteditable=false aria-label=hunter6x>@hunter7x</span></p></div>
            <div class="at f" id=bare contenteditable="" style="left:40px;top:80px"><p id=line>hunter8x</p><p><img id=face alt=hunter9x style="width:20px;height:20px"> <i id=slant title=hunter10x>hunter11x</i></p></div>
            <div class="at f" id=flat contenteditable=plaintext-only aria-label=Message style="left:40px;top:140px">hunter12x</div>
            <div class="at f" id=flatbare contenteditable=plaintext-only style="left:40px;top:200px">hunter13x</div>
            <div class="at f" id=box role=textbox tabindex=0 aria-label=Reply style="left:40px;top:260px"><p id=inbox>hunter14x</p><p title=hunter15x>hunter16x</p></div>
            <div class="at f" id=boxbare role=textbox tabindex=0 style="left:40px;top:320px"><p id=inbare>hunter17x</p><p title=hunter18x>hunter19x</p></div>
            <div class="at f" id=find role=searchbox tabindex=0 aria-label="Find a town" style="left:40px;top:380px">hunter20x</div>
            <div class="at f" id=findbare role=searchbox tabindex=0 style="left:40px;top:440px">hunter21x <i title=hunter22x>hunter23x</i></div>
            <label class=at for=pick style="left:40px;top:500px">Repeat</label>
            <button class="at f" id=pick role=combobox style="left:140px;top:500px;width:200px">hunter24x</button>
            <div class="at f" id=pickbare role=combobox tabindex=0 style="left:40px;top:560px">hunter25x</div>
            <b class=at id=says style="left:400px;top:20px">Answer to Ann</b>
            <div class="at f" id=named contenteditable aria-labelledby="says named" style="left:400px;top:50px">hunter26x</div>
            <input class="at f" id=by aria-labelledby=first style="left:400px;top:110px">
            <label class="at f" id=around style="left:400px;top:170px">Write to us <span role=textbox>hunter27x</span><span contenteditable>hunter28x</span></label>
            <div class="at f" id=card style="left:400px;top:230px"><div contenteditable style="margin-left:40px"><span title=hunter29x aria-label=hunter30x>hunter31x</span></div></div>
            <div class="at f" id=dots contenteditable aria-label=Code style="left:400px;top:290px;-webkit-text-security:disc">hunter32x</div>
            <div class="at f" id=style style="left:400px;top:350px;-webkit-user-modify:read-write"><p id=styled>hunter33x</p><p>hunter34x</p></div>
            <iframe class=at id=sheet src="/sheet" style="left:400px;top:410px;width:300px;height:100px;border:0"></iframe>
            <canvas class=at id=canvas style="left:400px;top:530px;width:300px;height:60px;background:#eee"></canvas>
            <p class=at id=text style="left:400px;top:610px;width:500px">Words of the page, <span id=mid contenteditable>hunter35x</span> and more of them.</p>"##
        }
        "/sheet" => r#"<p id=cell style="margin:20px">hunter36x</p><p>hunter37x</p><script>document.designMode = 'on'</script>"#,
        _ => return ("404 Not Found".into(), String::new()),
    };
    html(&format!("{RECORDS}{body}"))
}

pub fn fields(rig: &mut dyn Picks) {
    let (_server, mut desk) = open_at(rig, page, "/typed");
    let origin = site(&mut desk);
    let mut told = Vec::new();
    let mut is = |desk: &mut Desk, name: &str, target: Target, label: &str, text: &str| {
        let all = shared(&[&target]);
        if target.label != format!("{label} · {origin}") || target.excerpt.text != text || all.contains("hunter") || format!("{target:?}").contains("hunter") {
            told.push(format!("{name}: {all}"));
        }
        desk.pilot.remove(Slot::A);
        desk.settle();
    };
    for (name, label, text) in [
        ("#note", "textbox “Comment”", ""),
        // What is in a field is a part of it.
        ("#first", "textbox “Comment”", ""),
        ("#bold", "textbox “Comment”", ""),
        ("#link", "textbox “Comment”", ""),
        ("#who", "textbox “Comment”", ""),
        ("#bare", "textbox", ""),
        ("#line", "textbox", ""),
        ("#face", "textbox", ""),
        ("#slant", "textbox", ""),
        ("#flat", "textbox “Message”", ""),
        ("#flatbare", "textbox", ""),
        ("#box", "textbox “Reply”", ""),
        ("#inbox", "textbox “Reply”", ""),
        ("#boxbare", "textbox", ""),
        ("#inbare", "textbox", ""),
        ("#find", "searchbox “Find a town”", ""),
        ("#findbare", "searchbox", ""),
        ("#pick", "combobox “Repeat”", ""),
        ("#pickbare", "combobox", ""),
        // Its name is beside it, and in part what it holds; and what names this
        // one is in a field.
        ("#named", "textbox “Answer to Ann”", ""),
        ("#by", "textbox", ""),
        // A field is in them.
        ("#around", "label “Write to us”", "Write to us"),
        ("#card", "div", ""),
        ("#dots", "textbox “Code”", ""),
        ("#style", "textbox", ""),
        ("#styled", "textbox", ""),
    ] {
        let [x, y, _, h] = desk.at(name, 1.0);
        // Below its words, where that is another element than those.
        let down = if ["#note", "#bare", "#box", "#boxbare", "#style"].contains(&name) { h - 2.0 } else { h / 2.0 };
        let target = desk.pick_at(name, x + 3.0, y + down);
        desk.is_on(Slot::A, name, 1.0);
        assert_eq!(target.excerpt.withheld, (name == "#dots").then_some(Withheld::HiddenValue), "{name}");
        is(&mut desk, name, target, label, text);
    }
    // All of a page in this one is a field.
    let [left, top, ..] = desk.at("#sheet", 1.0);
    let target = desk.pick_at("#cell", left + 40.0, top + 30.0);
    is(&mut desk, "#cell", target, "textbox", "");
    assert_eq!(log(&mut desk), "");
    // What is selected in a field is not there to be pointed at.
    desk.js("getSelection().setBaseAndExtent(first.firstChild, 0, first.firstChild, 8)");
    desk.settle();
    assert_eq!(desk.js("String(getSelection())"), "hunter1x");
    let (x, y) = desk.middle("#canvas");
    let why = desk.refused(x, y);
    let [x, y, _, h] = desk.at("#first", 1.0);
    let target = desk.pick_at("the selection", x + 10.0, y + h / 2.0);
    is(&mut desk, "the selection", target, "textbox “Comment”", "");
    // Of one that goes over a field only the rest is.
    desk.js("getSelection().setBaseAndExtent(text.firstChild, 9, text.lastChild, 9)");
    desk.settle();
    let [x, y, _, h] = desk.at("#text", 1.0);
    let target = desk.pick_at("a longer one", x + 90.0, y + h / 2.0);
    is(&mut desk, "a longer one", target, "selected text “the page, and more”", "the page, and more");
    assert!(told.is_empty(), "{}", told.join("\n"));
    assert!(why.contains("drawing"), "{why}");
    assert!(!desk.heard.contains("hunter"), "{}", desk.heard);
}
