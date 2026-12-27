//! Files that are no pictures: a PDF and a Word document, for an agent and for a
//! terminal.

use nyx_remote::{AgentFile, Mime, UploadKind, Uploaded};

use super::pictures::{HANDS, drawn, has_read, kept, takes_none, why};
use super::*;

/// A page that says `line`.
fn pdf(line: &str) -> Vec<u8> {
    let text = format!("BT /F1 24 Tf 72 700 Td ({line}) Tj ET");
    let parts = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".into(),
        format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    let (mut file, mut table) = ("%PDF-1.4\n".to_string(), "0000000000 65535 f \n".to_string());
    for (n, part) in (1..).zip(&parts) {
        table += &format!("{:010} 00000 n \n", file.len());
        file += &format!("{n} 0 obj\n{part}\nendobj\n");
    }
    let start = file.len();
    (file + &format!("xref\n0 6\n{table}trailer << /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n")).into_bytes()
}

/// A Word document that says `line`, as macOS makes one.
fn docx(line: &str) -> Vec<u8> {
    let (from, to) = (home("letter.txt"), home("letter.docx"));
    std::fs::write(&from, line).unwrap();
    assert!(Command::new("/usr/bin/textutil").args(["-convert", "docx", "-output"]).args([&to, &from]).status().unwrap().success());
    std::fs::read(to).unwrap()
}

pub(super) fn sends(session: &Session, bytes: &[u8], name: &str) -> Uploaded {
    session.upload_file_while(bytes, name, "", WAIT, |_| true).unwrap()
}

fn attached(name: &str, bytes: &[u8]) -> AgentFile {
    AgentFile { name: name.into(), size: Some(bytes.len() as u64), kind: UploadKind::File }
}

#[test]
#[ignore = "types into a NyX that runs; see the top of the file"]
fn a_phone_sends_files_to_an_agent_and_to_a_terminal() {
    if takes_none() {
        return println!("skipped: this NyX takes no files");
    }
    let (addr, paired) = paired("Filing phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    println!("{:?}", session.welcome());
    assert!(session.welcome().has(feature::UPLOAD_FILES) && session.welcome().limits.is_some_and(|limits| limits.file == Some(32 * 1024 * 1024)));
    let (plan, letter) = (pdf("The plan"), docx("Dear reader"));
    let sent = sends(&session, &plan, "../Q3/Plan Q3.PDF");
    println!("{sent:?}");
    assert_eq!((sent.name.as_deref(), sent.size, sent.kind, sent.width), (Some("Plan Q3.PDF"), Some(plan.len() as u64), Some(UploadKind::File), None));
    let plan_path = kept().pop().unwrap();
    assert!(plan_path.ends_with("Plan_Q3.pdf") && std::fs::read(&plan_path).unwrap() == plan);
    let marks = Command::new("/usr/bin/xattr").arg("-l").arg(&plan_path).output().unwrap();
    println!("{}", String::from_utf8_lossy(&marks.stdout));
    assert!(String::from_utf8_lossy(&marks.stdout).contains("com.apple.quarantine: 0083;"));
    let word = sends(&session, &letter, "Thư gửi.docx").file;
    let letter_path = kept().pop().unwrap();
    assert!(letter_path.ends_with("Thu_gui.docx"));

    // A shell gets the path, and does not run it.
    session.term_type(id, "wc -c ", WAIT).unwrap();
    session.term_paste_file(id, &sent.file, WAIT).unwrap();
    std::thread::sleep(SECS(1));
    let screen = |session: &Session| session.term_open(id, WAIT).unwrap().lines.iter().map(text).collect::<String>();
    let counted = format!("{} /", plan.len());
    assert!(screen(&session).contains(&format!("wc -c {}", plan_path.display())) && !screen(&session).contains(&counted), "{}", screen(&session));
    session.term_type(id, "\r", WAIT).unwrap();
    std::thread::sleep(SECS(1));
    assert!(screen(&session).contains(&counted), "{}", screen(&session));

    // An agent gets the pictures first, then the files with the text, as one prompt.
    let mut desk = Desk::new(session, id, "claude");
    desk.tells("session_start");
    desk.state_is(State::Idle);
    let pasted = |text: &str| format!("<esc>[200~{text}<esc>[201~");
    let both = [sent.file.clone(), word];
    desk.session.agent_reply_with(id, " Compare them ", &both, HANDS).unwrap();
    let typed = format!("@{}\n@{}\nCompare them", plan_path.display(), letter_path.display());
    let mut all = pasted(&typed) + "<return>";
    has_read(&desk, &all);
    let picture = desk.session.upload(&drawn(4), Mime::Png, Some("a.png"), WAIT).unwrap().file;
    let picture_path = kept().pop().unwrap();
    desk.session.agent_reply_with(id, "Look", &[sent.file.clone(), picture], HANDS).unwrap();
    all += &format!("{}{}<return>", pasted(&picture_path.display().to_string()), pasted(&format!("\n@{}\nLook", plan_path.display())));
    has_read(&desk, &all);
    desk.session.agent_reply_with(id, "", &both[..1], HANDS).unwrap();
    all += &format!("{}<return>", pasted(&format!("@{}\n", plan_path.display())));
    has_read(&desk, &all);

    // The conversation has them beside the text.
    desk.opens();
    desk.writes(&(json!({ "type": "user", "uuid": "p-files", "message": { "role": "user", "content": typed } }).to_string() + "\n"));
    let is = AgentItem::Prompt { id: "p-files".into(), text: "Compare them".into(), pictures: vec![], files: vec![attached("Plan Q3.PDF", &plan), attached("Thư gửi.docx", &letter)], queued: false };
    desk.wait("the prompt", |desk| desk.view.items.last() == Some(&is));
    assert!(why(desk.session.agent_reply_with(id, "x", &["made-up".into()], HANDS)).contains("send it again"));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}

/// Waits for `word`, and allows what it asks for until then.
fn answers(desk: &mut Desk, word: &str) {
    let says = |desk: &Desk| desk.view.items.iter().any(|item| matches!(item, AgentItem::Message { markdown, .. } if markdown.to_uppercase().contains(word)));
    loop {
        desk.wait(word, |desk| says(desk) || desk.view.ask.is_some());
        let Some(ask) = desk.view.ask.clone() else { break };
        println!("it asks {ask:?}");
        desk.session.agent_approve(desk.pane, ask.id(), WAIT).unwrap();
        desk.wait("no question", |desk| desk.view.ask.as_ref() != Some(&ask));
    }
    desk.is_done();
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn the_real_claude_reads_a_file_from_a_phone() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("File phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    desk.opens();
    let plan = pdf("The code word is TAMARIND.");
    let file = sends(&desk.session, &plan, "Plan.pdf").file;
    desk.session.agent_reply_with(id, "What is the code word in this file? Say only the word.", &[file], HANDS).unwrap();
    println!("{}", desk.shown());
    answers(&mut desk, "TAMARIND");
    let prompt = |desk: &Desk, n: usize| desk.view.items.iter().filter_map(|item| if let AgentItem::Prompt { text, pictures, files, .. } = item { Some((text.clone(), pictures.len(), files.clone())) } else { None }).nth(n);
    assert_eq!(prompt(&desk, 0), Some(("What is the code word in this file? Say only the word.".into(), 0, vec![attached("Plan.pdf", &plan)])));

    // A picture and a text in one prompt.
    let list = b"item,word\ncode,QUINCE\n";
    let files = [sends(&desk.session, list, "list.csv").file, desk.session.upload(&drawn(16), Mime::Png, Some("a.png"), WAIT).unwrap().file];
    desk.session.agent_reply_with(id, "Say the word in the picture, then the code word in the list. Only these two words.", &files, HANDS).unwrap();
    answers(&mut desk, "QUINCE");
    println!("{}", desk.shown());
    let (text, pictures, files) = prompt(&desk, 1).expect("the second prompt");
    println!("{text:?}");
    assert!(text.ends_with("Only these two words.") && !text.contains("phone-uploads"));
    assert_eq!((pictures, files), (1, vec![attached("list.csv", list)]));
    assert!(desk.view.items.iter().any(|item| matches!(item, AgentItem::Message { markdown, .. } if markdown.contains("MANGO") && markdown.contains("QUINCE"))));
    desk.leaves();
    desk.wait("its end", |desk| matches!(desk.view.status, AgentStatus::Stopped { .. }));
    told(&["remote", "remove", &paired.device_id.to_string()]);
}
