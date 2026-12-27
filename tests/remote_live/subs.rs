//! Subagents of the real Claude Code, and what a phone is told of the model. See the
//! top of the tests for `NYX_CLAUDE`.

use nyx_remote::{SubAgent, SubState};

use super::*;

const NAME: &str = "Read the notes";

impl Desk {
    /// The step that started a subagent, and what is told of it.
    fn sub(&self) -> Option<(String, SubAgent)> {
        self.view.items.iter().find_map(|item| if let AgentItem::Step(step) = item { Some((step.id.clone(), step.agent.clone()?)) } else { None })
    }

    fn sub_is(&mut self, state: SubState) -> (String, SubAgent) {
        self.wait(&format!("a subagent that is {state:?}"), |desk| desk.sub().is_some_and(|(_, agent)| agent.state == state));
        self.sub().unwrap()
    }

    /// Lets the subagent do what it asks for, which says that it is the one that asks.
    fn allows_the_sub(&mut self, item: &str) {
        let ask = self.asks();
        let Some(AgentAsk::Permission(asked)) = self.view.ask.clone() else { panic!("{:#?}", self.view.ask) };
        println!("asked: {asked:?}");
        let by = asked.agent.expect("who asks");
        assert_eq!((&*by.name, by.item.as_deref()), (NAME, Some(item)));
        self.wait("the question beside the subagent", |desk| desk.subs.get(item).is_some_and(|view| view.ask.is_some() && view.status == AgentStatus::Waiting));
        self.session.agent_approve(self.pane, &ask, WAIT).unwrap();
    }
}

#[test]
#[ignore = "talks to the real Claude Code; see the top of the file"]
fn a_subagent_of_the_real_claude_is_followed() {
    let Ok(start) = std::env::var("NYX_CLAUDE") else { return println!("skipped: no NYX_CLAUDE") };
    let (addr, paired) = paired("Subagent phone");
    let (session, id) = in_a_new_tab(&addr, &paired);
    let mut desk = Desk::real(session, id, &start);
    desk.opens();
    desk.says(&format!(
        "Use the Agent tool once, in the background, with subagent_type general-purpose and the description '{NAME}', to have a subagent read notes.txt and then run the shell command `touch sub.txt`. Do nothing else, and say only: started."
    ));
    let (item, agent) = desk.sub_is(SubState::Running);
    println!("{agent:?}");
    assert_eq!(agent.name, NAME);
    let view = desk.session.agent_sub(id, &item, WAIT).unwrap();
    desk.subs.insert(item.clone(), view);
    desk.wait("one that works", |desk| desk.view.agents_running == 1);
    desk.allows_the_sub(&item);
    let (same, agent) = desk.sub_is(SubState::Done);
    println!("{agent:?}");
    assert_eq!(same, item);
    assert!(agent.id.is_some() && agent.ended >= agent.started && agent.steps.is_some_and(|steps| steps >= 2));
    let of = item.clone();
    desk.wait("the end of the subagent", |desk| desk.subs[&of].status == AgentStatus::Finished && matches!(desk.subs[&of].items.last(), Some(AgentItem::Message { .. })));
    println!("{:#?}", desk.subs[&item]);
    desk.is_done();
    desk.wait("nobody that works", |desk| desk.view.agents_running == 0);
    desk.wait("what it runs with", |desk| desk.view.info.as_ref().is_some_and(|info| info.context_pct.is_some() && info.cost.is_some()));
    println!("{:?}", desk.view.info);
    let report = desk.session.agent_detail(id, &item, WAIT);
    println!("{report:?}");
    // What it did can be read as the steps of its agent.
    let ran = desk.subs[&item].items.iter().find_map(|item| if let AgentItem::Step(step) = item { (step.kind == StepKind::Run).then(|| step.id.clone()) } else { None });
    // That command said nothing.
    println!("{:?}", desk.session.agent_sub_detail(id, &item, &ran.unwrap(), WAIT));

    // It goes on later, and is the same.
    let before = desk.subs[&item].items.len();
    desk.says("Send that same subagent a message with SendMessage (do not start another): it should say how many lines notes.txt has. Then say only: sent.");
    let of = item.clone();
    desk.wait("more of the subagent", |desk| desk.subs[&of].items.len() > before + 1 && desk.subs[&of].status == AgentStatus::Finished);
    println!("{:#?}", &desk.subs[&of].items[before..]);
    assert!(matches!(&desk.subs[&of].items[before], AgentItem::Prompt { text, .. } if !text.contains("coordinator")));
    desk.is_done();
    let started = desk.view.items.iter().filter(|item| matches!(item, AgentItem::Step(step) if step.agent.is_some())).count();
    println!("{started} subagents: {:?}", desk.sub());
    assert_eq!((started, desk.sub().unwrap().0), (1, item));
    desk.leaves();
}
