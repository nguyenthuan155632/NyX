use nyx_review::Status;

use super::*;
use crate::gitpanel::findings::tests::World;

#[test]
fn a_message_is_asked_for_and_nothing_is_committed() {
    let text = message("/Users/lan/shop");
    assert!(text.starts_with(MESSAGE) && text.contains("/Users/lan/shop. ") && text.contains("`git diff --cached`") && text.contains("Do not commit"));
}

#[test]
fn the_message_is_taken_out_of_the_answer() {
    assert_eq!(message_in("Here:\n\n```\nAdd a cart\n\nWith two lines.\n```\nIs that right?").as_deref(), Some("Add a cart\n\nWith two lines."));
    assert_eq!(message_in("```sh\ngit diff --cached\n```\nSo:\n````text\nShow ``` in the docs\n```\nx\n```\n````").as_deref(), Some("Show ``` in the docs\n```\nx\n```"));
    assert_eq!(message_in("  Add a cart\n").as_deref(), Some("Add a cart"));
    assert_eq!(message_in("```\nAdd a cart").as_deref(), Some("```\nAdd a cart"), "never closed");
    assert_eq!((message_in(" \n"), message_in("```\n\n```")), (None, None));
}

#[test]
fn what_a_hook_printed_goes_along_and_cannot_end_its_fence() {
    let refusal = |words: &str| GitRefusal { what: "A hook refused the commit.".into(), words: words.into() };
    let text = mend("/shop", &refusal("lint: ```\nerror: 1\n"));
    assert!(text.contains("A hook refused the commit.") && text.contains("\n````\nlint: ```\nerror: 1\n````\n") && text.contains("Do not commit"), "{text}");
    assert!(!mend("/shop", &refusal(" ")).contains("```"));
    let long = (0..5000).map(|n| format!("line {n}\n")).collect::<String>();
    let text = mend("/shop", &refusal(&long));
    assert!(text.len() < MAX_WORDS + 500 && text.contains("\nline 4999\n") && !text.contains("line 0\n"));
}

#[test]
fn a_review_goes_to_the_git_panel() {
    let text = review(Some(" Look at the cart. "));
    for part in ["nyx review start", "nyx review add ID --json -", "nyx review finish ID", "\n\nLook at the cart.\n\n", "Do not change the code"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(review(None), review(Some("  ")));
    assert!(text.contains("review that, and not the working tree") && text.contains("--pr NUMBER") && text.contains("in the folder of that repository"), "{text}");
    assert!(review(None).starts_with("Review the current changes in this repository"));
}

#[test]
fn a_review_is_gone_on_with_where_it_was_or_as_a_new_one() {
    let mut w = World::new("prompts");
    let (id, _) = w.start("The cart's \"end\"");
    w.add(&id, "f1", (12, 12));
    let review = w.service.reviews().iter().find(|review| review.id == id).unwrap().clone();
    let own = go_on(&review, true);
    assert!(own.contains("nyx review list r_1") && own.contains("nyx review finish r_1") && !own.contains("nyx review start"), "{own}");
    let other = go_on(&review, false);
    assert!(other.contains(r#"nyx review start --base main --title 'The cart'\''s "end"' --agent"#), "{other}");
    assert!(other.contains("leave them out:\n- “") && !other.contains("r_1"), "{other}");

    let item = &review.items[0];
    let own = again(&review, item, true);
    assert!(own.contains("nyx review status r_1 f1 resolved") && own.contains("nyx review add r_1 --json -") && own.contains("in src/checkout.ts"), "{own}");
    let other = again(&review, item, false);
    assert!(other.contains("nyx review start --base main") && !other.contains("nyx review status"), "{other}");
    assert_eq!(item.standing.status, Status::Open);
}

#[test]
fn each_comparison_is_started_again_as_it_was() {
    let mut w = World::new("prompts-starts");
    let (id, _) = w.start("T");
    let mut review = (**w.service.reviews().iter().find(|review| review.id == id).unwrap()).clone();
    let mut of = |comparison| {
        review.comparison = comparison;
        start(&review)
    };
    assert_eq!(of(Comparison::Working), "--title T --agent YOUR-NAME");
    assert_eq!(of(Comparison::Staged), "--staged --title T --agent YOUR-NAME");
    assert_eq!(of(Comparison::Commit { commit: "abcd1234".into() }), "--commit abcd1234 --title T --agent YOUR-NAME");
    assert_eq!(of(Comparison::PullRequest { number: 7 }), "--pr 7 --title T --agent YOUR-NAME");
    assert_eq!(of(Comparison::Branch { base: "a b".into() }), "--base 'a b' --title T --agent YOUR-NAME");
}
