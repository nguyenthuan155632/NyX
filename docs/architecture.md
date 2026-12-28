# How NyX is built

## Where to change what

`App` is declared in [`src/main.rs`](../src/main.rs); its methods are in
[`src/app.rs`](../src/app.rs) and `src/app/`. It needs a window and a GPU, so no
test makes one: the commands test the parts its methods are made of.

| Task | Start at | Who changes the state | Rule | Test |
| --- | --- | --- | --- | --- |
| Give a pane its number | `PaneIds` in [`src/workspace.rs`](../src/workspace.rs) | Only `PaneIds::fresh`. `Pane::start` uses the `PaneId` up | No number is given twice in a run, so what a closed pane still tells reaches no other pane | `cargo test --locked -p nyx --bin nyx workspace` |
| Split a pane | `App::split` in [`src/app/opening.rs`](../src/app/opening.rs); for a page beside a terminal `App::add_page_beside` in [`src/app/webopening.rs`](../src/app/webopening.rs) | Both, in the tab's `Tree` ([`src/panes.rs`](../src/panes.rs)) and in `App::panes` | A pane is in both or in neither: one that does not start is taken out of the `Tree` again | `cargo test --locked -p nyx --bin nyx -- panes::tests --skip webpanes` |
| Restore the panes of a session | `numbered` and `App::restore_tab` in [`src/app/saving.rs`](../src/app/saving.rs) | `numbered` gets the numbers from `PaneIds`, `restore_tab` makes the panes | No number is saved. The shell that was started early keeps the one it has, every other pane gets a new one, and a tab whose saved panes form no tree uses none | `cargo test --locked -p nyx --bin nyx restored` |
| Close a pane, a tab or a window | `Teardown::close` in [`src/app/teardown.rs`](../src/app/teardown.rs) | Only that takes panes, and the views of their pages, out of `App`. [`src/app/close.rs`](../src/app/close.rs) changes the `Tree` and the windows | The commands that wait for a page are answered first (`Teardown::leave`), then its pane goes, then its view. A page that lost only its terminal stays | `cargo test --locked -p nyx --bin nyx teardown` |
| Replace a web pane, to show its page in the other engine | `App::show_page_in` in [`src/app/webopening.rs`](../src/app/webopening.rs) | It puts a new pane in the place of the old one, which `Teardown::close` takes away | The new pane has a number and a page of its own: nothing meant for the old one reaches it | `cargo test --locked -p nyx --bin nyx teardown` |
| Answer a `nyx web` command | `App::web_request` in [`src/app/webevents.rs`](../src/app/webevents.rs) | `Page::command` in [`src/browsing/navigation.rs`](../src/browsing/navigation.rs) decides, `App::web_effects` in [`src/app/webopening.rs`](../src/app/webopening.rs) carries it out | A command has one ticket, and only the first `Tickets::reply` to it counts ([`src/webpanes.rs`](../src/webpanes.rs)) | `cargo test --locked -p nyx --bin nyx -- webpanes browsing::tests` |
| Answer a command for a session of a run | `App::swarm_request` in [`src/app/swarm.rs`](../src/app/swarm.rs), see [how a request is routed](browser-swarm.md#how-a-request-is-routed) | `Swarm` in [`src/swarm.rs`](../src/swarm.rs) has the runs and sessions and says whether a handle is good. `Teardown::close` tells it which pages went (`Swarm::pages_gone`) | A request that names a session never goes to the page of its terminal, whatever is wrong with it, and one that names none never to the page of a session (`own_page`, `page_to_adopt`). Only the reply that makes a handle prints it | `cargo test --locked -p nyx --bin nyx swarm`, and `scripts/swarm-check.sh DIR` in the real app |
| Say when a task of a run goes on, or ends | `Swarm::asks` and `Swarm::admit` in [`src/swarm/admission.rs`](../src/swarm/admission.rs), `Swarm::end` in [`src/swarm/ending.rs`](../src/swarm/ending.rs), see [what goes on when](browser-swarm.md#what-goes-on-when) | Only those two files change a `State`. `App::swarm_time` in [`src/app/swarm.rs`](../src/app/swarm.rs) asks after every event who goes on and what is out of time. `Line` ([`src/app/swarm/line.rs`](../src/app/swarm/line.rs)) has the commands that wait | Places are not counted anywhere: a task has one as long as it is `Running`. A task ends once, and what comes later changes nothing. A command that waited goes on with the ticket it had | `cargo test --locked -p nyx --bin nyx swarm` |
| Show what the runs are at, or do something about it | `Swarm::overview` in [`src/swarm/overview.rs`](../src/swarm/overview.rs), `App::show_swarm` in [`src/app/swarm/shown.rs`](../src/app/swarm/shown.rs), `App::swarm_deed` in [`src/app/swarm/chosen.rs`](../src/app/swarm/chosen.rs), see [how the list is made](browser-swarm.md#how-the-list-is-made) | `Showing` has the overview for the chip, the list and the badges. `List` in [`src/swarmlist.rs`](../src/swarmlist.rs) has which row is lit, for each window | What changes a run counts `Swarm::changes` up, and what changes a page calls `Showing::page_changed`: nothing is polled, and nothing is drawn more often than `Pulse` says. The list never opens by itself. No command of a program does what its buttons do | `cargo test --locked -p nyx --bin nyx swarm workers`, and `scripts/swarm-check.sh DIR hands` in the real app |
| Say what is left when a run is over | `Teardown::close_run` and `gives_page_away` in [`src/app/swarm/turns.rs`](../src/app/swarm/turns.rs), see [how a run ends](browser-swarm.md#how-a-run-ends) | A page that is given away has no session any more, and keeps its `Apart` | Each command is answered once. All pages close but those the person has, and those have nothing to do with the run then. What is held is told by `App::holds` | `cargo test --locked -p nyx --bin nyx swarm_over`, and `scripts/swarm-check.sh DIR control` in the real app |
| Keep what a task found | `Swarm::takes` in [`src/swarm/report.rs`](../src/swarm/report.rs) | `Record` in [`src/swarm/record.rs`](../src/swarm/record.rs) has it for each attempt, and `Swarm::results` ([`src/swarm/results.rs`](../src/swarm/results.rs)) tells it. [`src/swarm/sending.rs`](../src/swarm/sending.rs) shortens in the client what is too long to be sent, [`src/blot.rs`](../src/blot.rs) finds a secret in all its forms, and [`src/swarm/clock.rs`](../src/swarm/clock.rs) says when something was | What was not reported is never a pass, and what failed is not taken back. No handle and no secret value of `--data` is in a result. The build that was served is told by the rule of the one asked for (`tells`), or the two are never the same. A retry leaves the attempts before as they are | `cargo test --locked -p nyx --bin nyx swarm::` |
| Say where a page keeps its cookies and logins | `Web::store` in [`src/app/web.rs`](../src/app/web.rs) | `RunShares` in [`src/app/swarm/shares.rs`](../src/app/swarm/shares.rs) says whether a session's page has a place apart: its own `Apart` ([`src/webview/apart.rs`](../src/webview/apart.rs)), or the one that sessions of its run share. Else it has a profile, as every other page | A session's page has the profile that `agent_profile` says for any page of an agent (in Chrome the Chrome profile), unless it asked for a place apart; then it gets that or none, and never the logins of another run. Whose page it is, and so that nothing of it is remembered, goes by `Web::of_run`, not by where its logins are. What is set for a store or for Chrome's profile is set for each `Apart` too (`data_store`, `denies`) | `cargo test --locked -p nyx --bin nyx swarm_tests`, and with real pages `cargo test --locked -p nyx --test webkit -- --ignored apart` and `cargo test --locked -p nyx --bin nyx -- --ignored tests::apart` |
| Write down something about a web page | `Web::kept` in [`src/app/web.rs`](../src/app/web.rs) | What has the file, such as `WebStores` | Nothing is written of a private page or of a session's | `cargo test --locked -p nyx --bin nyx swarm_tests` |
| Add or change a source of Pilot | `Source` in [`src/pilot/target.rs`](../src/pilot/target.rs), with its rules in a module beside [`src/pilot/terminal.rs`](../src/pilot/terminal.rs) and an arm in each function of [`src/app/pilot/sources.rs`](../src/app/pilot/sources.rs); for pages also [`src/app/pilot/pages.rs`](../src/app/pilot/pages.rs) and [`assets/pilot.js`](../assets/pilot.js), with [`assets/follow.js`](../assets/follow.js) for when to look again | `sources::pick` gives a `Target` to the window's `Pilot` ([`src/pilot.rs`](../src/pilot.rs)), which alone holds A and B. `sources::forget` lets go of it | What is pointed at is told nothing and is not changed. A target is what was picked or it is gone, for good (`Look::Gone`): what looks the same is never taken for it | `cargo test --locked -p nyx --bin nyx -- pilot::sources pilot::tests`; real pages: `cargo test --locked -p nyx --test webkit -- --ignored pilot-web-` |
| Change what is shared with an agent | `compose_all` in [`src/pilot/payload.rs`](../src/pilot/payload.rs); what one target gives is its `Excerpt` | `Pilot::next` in [`src/pilot/steps.rs`](../src/pilot/steps.rs) makes the text that goes, `Pilot::payload` the one that is copied | What goes is what was shown: any change ends the review (`Pilot::written`). The bounds hold, what is left out is said, and what is withheld has no text at all | `cargo test --locked -p nyx --bin nyx -- pilot::payload pilot::steps` |
| Put a draft in an agent's prompt | `App::pilot_next` in [`src/app/pilot/delivery.rs`](../src/app/pilot/delivery.rs); which agent is up to [`src/pilot/destination.rs`](../src/pilot/destination.rs) | Only `deliver` writes to a pane, right after `destination::recheck` and with the terminal held | It goes once, to the agent that was shown, as one bracketed paste with no Return in it or after it. When it cannot, nothing is written and the draft is kept. One that is broken off is ended for the agent that has a part of it, and for nobody else (`Pty::write_to`). What was typed there after it, before that was known, goes with it: no Return sends a part. A draft that is closed on its way is kept until that is known (`Win::pilot_apart`, `App::pilot_went`) | `cargo test --locked -p nyx --bin nyx -- pilot::delivery pilot::destination` and `cargo test --locked -p nyx-pty --test guarded` |
| Answer `nyx pilot` | `App::pilot_request` in [`src/app/pilot/pointing.rs`](../src/app/pilot/pointing.rs); the words are an `Order` of [`src/instance/pilot.rs`](../src/instance/pilot.rs) | `answer_in` there, which changes the `Reply` ([`src/pilot/reply.rs`](../src/pilot/reply.rs)) of the request and nothing else | It counts for a process that the system says runs in the pane that got the request, whatever the command says of itself. Everybody else gets the same answer (`UNKNOWN`) | `cargo test --locked -p nyx --bin nyx -- pilot::pointing pilot::reply instance::pilot cli::pilot` |
| Show an agent's mark | `show` in [`src/app/pilot/pointing.rs`](../src/app/pilot/pointing.rs); [`src/ui/pilotbar/ghost.rs`](../src/ui/pilotbar/ghost.rs) draws it, and `App::sync_pilot` in [`src/app/pilot/pages.rs`](../src/app/pilot/pages.rs) over a page | `Reply::point` and `Reply::clear`. `App::see_marks` takes away what is gone before each frame | It is on its target or nowhere, takes no click, and nothing is due while it rests (`Reply::due`) | `cargo test --locked -p nyx --bin nyx -- pilot::pointing pilotbar` |
| Show the mark on a finding | `found_in` in [`src/app/pilot/found.rs`](../src/app/pilot/found.rs); [`src/ui/pilotbar/found.rs`](../src/ui/pilotbar/found.rs) draws it as an agent's | Nobody keeps one: it is looked up for every frame. `Findings::lit_on` in [`src/gitpanel/findings/lit.rs`](../src/gitpanel/findings/lit.rs) tells the lines of the page that shows, and `Following::marked` in [`src/app/following.rs`](../src/app/following.rs) which editor has them | It is about the place the person went to, and is there only while the diff or the editor has the lines as reviewed. No answer says where it goes, so a late one cannot move it. It is not A or B, takes no click, and nothing is due because of it | `cargo test --locked -p nyx --bin nyx -- pilot::found findings::lit pilotbar::found following` |
| Ask an agent to repair findings | `Findings::ask_repair` in [`src/gitpanel/findings/status.rs`](../src/gitpanel/findings/status.rs); the text is that of [`crates/nyx-review/src/repair.rs`](../crates/nyx-review/src/repair.rs) | The panel only asks (`Ask::Repair`). `App::ask_repair` in [`src/app/pilot/repair.rs`](../src/app/pilot/repair.rs) gives it to `Pilot::ask_for` ([`src/pilot/request.rs`](../src/pilot/request.rs)), as a part of the draft. `make_again` there has the panel make it again when the findings change, and before it is shown or goes | It goes the way of every draft: shown, inserted by the person, and begun by their Return. A text that the person changed is not made again. Asking changes no finding, and takes nothing from what is typed and pinned | `cargo test --locked -p nyx --bin nyx -- pilot::request pilot::repair findings::repair` |
| Tell a phone more of a pane | `told` in [`src/remote/facts.rs`](../src/remote/facts.rs), and `App::remote_workspace` in [`src/app/remote/snapshot.rs`](../src/app/remote/snapshot.rs) which gathers the facts; see [how NyX uses the remote](remote.md#how-nyx-uses-it) | Nobody keeps one: it is made when the server asks. `App::fronts_seen` in [`src/app/remote/watch.rs`](../src/app/remote/watch.rs) keeps what runs in each pane | Of a private page only the word `Private` leaves NyX, and of a pane that is kept on the Mac only how it is. It asks neither the disk nor a process | `cargo test --locked -p nyx --bin nyx remote::` |
| Say what an agent in a pane does | `App::agent_request` in [`src/app/agents.rs`](../src/app/agents.rs), for a hook that ran `nyx agent`; see [Agents in a pane](agents.md#in-nyx) | `Agents` in [`src/agents.rs`](../src/agents.rs), one for the app. `App::agent_changed` tells the phones | Only an agent that runs in that pane is heard. Of a pane that is kept on the Mac a phone gets the state and nothing else, and does nothing there: `Agents::is_kept` is asked wherever a phone sees or uses a pane | `cargo test --locked -p nyx --bin nyx agents::`, and [`tests/remote_live/agents.rs`](../tests/remote_live/agents.rs) by hand |
| Have a phone's screen follow a change | `App::remote_changed` in [`src/app/remote.rs`](../src/app/remote.rs), called by what changes the state | The server asks for the workspace again, and sends it only when it is another | Not for each byte of output or each frame | `cargo test --locked -p nyx-remote watching` |
| Do what a phone asks for | [`src/app/remote/requests.rs`](../src/app/remote/requests.rs), from an `Event` of [`src/remote/host.rs`](../src/remote/host.rs) | `App::tab_for_phone` and `App::answer_from_phone` | What was asked too long ago is not done. An agent gets its text through `deliver`, and Return only after it read that | `cargo test --locked -p nyx --bin nyx remote::`, and [`tests/remote_live.rs`](../tests/remote_live.rs) by hand |
| Show a phone a terminal, or let it type there | [`src/remote/screen.rs`](../src/remote/screen.rs) for the look, [`src/remote/inlaid.rs`](../src/remote/inlaid.rs) for the pictures in it, [`src/app/remote/terminals.rs`](../src/app/remote/terminals.rs) for the rest; see [how NyX uses the remote](remote.md#how-nyx-uses-it) | `App::keep_screens` lists the panes for the server, which reads them on its own threads | Reading leaves the damage of the renderer alone. The pane keeps its size, and closing one asks the phone, not the Mac | `cargo test --locked -p nyx --bin nyx remote::`, and [`tests/remote_live.rs`](../tests/remote_live.rs) by hand |
| Change what becomes of a picture or a file that a phone sent | [`src/app/remote/pictures.rs`](../src/app/remote/pictures.rs) for the agent and the terminal, [`src/remote/uploads.rs`](../src/remote/uploads.rs) for the files, [`src/remote/uploads/prompt.rs`](../src/remote/uploads/prompt.rs) for how one is written into a prompt and found there again; see [Pictures and files from a phone](remote.md#pictures-and-files-from-a-phone) | `App::pictures_from_phone` and `App::paste_picture`; the server's threads write the files | No name or path of a phone is used as one, and no phone learns a path. What the agent asks is looked at again before each paste and before Return | `cargo test --bin nyx -- uploads labels pictures`, and `agents::pictures` and `agents::files` of `tests/remote_live.rs` |
| Show a phone a repository or a review | [`src/remote/repos.rs`](../src/remote/repos.rs) and [`src/remote/reviews.rs`](../src/remote/reviews.rs); see [how NyX uses the remote](remote.md#how-nyx-uses-it) | Git has the one and `App.reviews` the other: a phone's word for a finding goes through `App::reviews_changed`, as that of the panel | Git runs on the threads of the server. `App::pane_worked` says when to read again, and nothing is polled | `cargo test --locked -p nyx --bin nyx remote::`, and [`tests/remote_live/repos.rs`](../tests/remote_live/repos.rs) by hand |
| Show a phone a page, a window or a screen | [`src/app/remote/look.rs`](../src/app/remote/look.rs), and [`src/remote/look.rs`](../src/remote/look.rs) for the picture; see [how NyX uses the remote](remote.md#how-nyx-uses-it) | The windows say what a picture is made of (`Sight`), and a thread of the server makes it. `App::page_looks_different` says when to take the next one | A private page is not offered, not shot and not touched, nor is a window or a screen that has one. The switches of the panel are asked each time | `cargo test --locked -p nyx --bin nyx look`, and [`tests/remote_live/look.rs`](../tests/remote_live/look.rs) by hand |
| Ask an agent for something for a phone | [`src/remote/prompts.rs`](../src/remote/prompts.rs) for the words, [`src/remote/asking.rs`](../src/remote/asking.rs) for who gets them | `App::request_from_phone` in [`src/app/remote/findings.rs`](../src/app/remote/findings.rs) | Only an agent that has nothing to do, never a shell. What others wrote is quoted | `cargo test --locked -p nyx --bin nyx remote::`, and [`tests/remote_live/asks.rs`](../tests/remote_live/asks.rs) by hand |
| Change the panel that pairs a phone | `Panel` in [`src/remote/panel.rs`](../src/remote/panel.rs); [`src/ui/phone.rs`](../src/ui/phone.rs) draws it | `App::phone_deed` in [`src/app/remote/shown.rs`](../src/app/remote/shown.rs) does what is chosen, `App::sync_pairing` in [`src/app/remote.rs`](../src/app/remote.rs) opens and closes the pairing | Phones can pair only while it is open, or `nyx remote pair` waits | `cargo test --locked -p nyx --bin nyx phone` |
| Save the session | `App::save_session` in [`src/app/saving.rs`](../src/app/saving.rs); the file is a `Session` of [`src/session.rs`](../src/session.rs) | What changes something calls `App::mark_session`. `save_session` writes a second later, and at quit | Where web pages were is removed only once no session file names it (`store_session`) | `cargo test --locked -p nyx --bin nyx -- saving session::tests` |
| Save the bookmarks | `WebStores::save` in [`src/webstores.rs`](../src/webstores.rs); the list is `Bookmarks` in [`src/bookmarks.rs`](../src/bookmarks.rs) | [`src/app/webbeside.rs`](../src/app/webbeside.rs) changes the list and calls `WebStores::bookmarked`. `WebStores::save` writes it seconds later | A file that could not be read is never replaced (`Bookmarks::held`). No bookmark is dropped that the person did not remove, also when there are more than fit | `cargo test --locked -p nyx --bin nyx bookmarks` |
| Save the web history | `Writer` in [`src/webstores/writer.rs`](../src/webstores/writer.rs); the list is `History` in [`src/webhistory.rs`](../src/webhistory.rs) | [`src/app/webbeside.rs`](../src/app/webbeside.rs) changes the list and calls `WebStores::visited`. `WebStores::save` gives a copy to `Writer`, whose thread writes it | Clearing (`WebStores::clear_history`) waits for that thread, or an older copy would bring pages back, and tells the person when the pages are still on disk | `cargo test --locked -p nyx --bin nyx webstores::writer` |
| Git status in the status line | `git::worker` in [`src/git.rs`](../src/git.rs) | `App::git_result` in [`src/app/ptyevents.rs`](../src/app/ptyevents.rs) puts what it found in `Pane::git` | What git printed counts as a whole or not at all (`run` in [`src/git/run.rs`](../src/git/run.rs), `status_records`) | `cargo test --locked -p nyx --bin nyx -- git::tests git::run --skip ui::` |
| Discard a change, or keep what was discarded | `Repo::discard` in [`crates/nyx-git/src/discard.rs`](../crates/nyx-git/src/discard.rs); the panel asks in [`src/gitpanel/overview/discarding.rs`](../src/gitpanel/overview/discarding.rs), a phone in [`src/remote/repos.rs`](../src/remote/repos.rs) | Only `Repo::discard` and `Repo::undo_discard` remove or replace a file of the person | The copy is made, and checked, before anything changes; what is staged is never touched; Git is never told to `--force`. Try it only in a repository made for that | `cargo test -p nyx-git --test discard`, `cargo test --bin nyx -- discard` |
| Git status in the Git panel | `Repo::status` in [`crates/nyx-git/src/status.rs`](../crates/nyx-git/src/status.rs) | `Shared::loaded` in [`src/gitpanel/shared.rs`](../src/gitpanel/shared.rs) takes what `status_job` read | A status that is cut off or late is an error, and the last one stays on screen. `records` in [`crates/nyx-git/src/run.rs`](../crates/nyx-git/src/run.rs) tells whether it is whole | `cargo test --locked -p nyx-git status` |
| Publish a review finding | `App::review_request` in [`src/app/reviews.rs`](../src/app/reviews.rs); the command is [`src/review.rs`](../src/review.rs) | Only `Service` in [`crates/nyx-review/src/service.rs`](../crates/nyx-review/src/service.rs) changes the reviews: `handle` for a message, `dismiss`, `rebind`, `say`, `checked` and `set_apart` for the person. `App::reviews_changed` gives a copy to `Panel::show_reviews` in [`src/gitpanel/arrivals.rs`](../src/gitpanel/arrivals.rs) after each change | A finding that comes in moves no focus, selection or scrolling. A hidden panel only learns which reviews the title bar tells of (`Panel::come_near`); it follows nothing, so that what was being written in it stays. Lines are marked only where the text is what it was when the finding was tied to it, else the finding is stale. Nothing of it goes to GitHub | `cargo test --locked -p nyx-review`, `cargo test --locked -p nyx --test review_cli` and `cargo test --locked -p nyx --bin nyx findings` |
| Say what becomes of a finding | `Store::stand` and `verify` in [`crates/nyx-review/src/store.rs`](../crates/nyx-review/src/store.rs) for a reviewer, `say` and `checked` for the person; the keys and the menu are [`src/gitpanel/findings/status.rs`](../src/gitpanel/findings/status.rs) | The panel only asks (`Ask::Say`); `App::review_ask` in [`src/app/following.rs`](../src/app/following.rs) has `Service` do it | A contributor is told by its token, which no answer but the first has, and no file. Only the person acknowledges or dismisses, and no reviewer takes back what they said. A check is apart from the status. A status reads no diff again (`Findings::carry`) | `cargo test --locked -p nyx-review store`, `cargo test --locked -p nyx --test review_cli` and `cargo test --locked -p nyx --bin nyx findings` |
| Take the results of browser tests as findings | `Results` in [`crates/nyx-review/src/swarm.rs`](../crates/nyx-review/src/swarm.rs), a `Source`; the command is [`src/review/browser.rs`](../src/review/browser.rs) | `Store::attempt` in [`crates/nyx-review/src/store.rs`](../crates/nyx-review/src/store.rs) keeps each `Attempt` in its review, beside the findings | An attempt never changes. Which came first is told by the clock of the day (`Attempt::order`), as an `Instant` stands still while the Mac sleeps. A finding is known by its task and assertion, and runs belong together by their suite, never by a message. What did not end by itself is no finding. No handle gets in | `cargo test --locked -p nyx-review swarm`, `cargo test --locked -p nyx --test review_cli swarm` and `cargo test --locked -p nyx --bin nyx reviewed` |
| Say whether a repair of such a finding holds | `Review::proof` in [`crates/nyx-review/src/proof.rs`](../crates/nyx-review/src/proof.rs), and `Report` in [`crates/nyx-review/src/report.rs`](../crates/nyx-review/src/report.rs) | `Store::prove` and `Store::attempt` set the check | Only the same assertion, tried again as it failed, on another build that the server does not deny, is a proof. All else is incomplete, with the reason, and changes nothing. What fails again is open again | `cargo test --locked -p nyx-review proof`, `cargo test --locked -p nyx-review report`, and `scripts/swarm-review-demo.sh DIR` in the real app |
| Show findings that are the same together | `Groups` in [`crates/nyx-review/src/alike.rs`](../crates/nyx-review/src/alike.rs) | `Findings::rows` in [`src/gitpanel/findings/rows.rs`](../src/gitpanel/findings/rows.rs) keeps the groups of each review until it changes | It is a fixed rule over what the reviewers said. Nothing is merged: each finding keeps its reviewer and status, and the person can take one out (`Item::apart`) | `cargo test --locked -p nyx-review alike` and `cargo test --locked -p nyx --bin nyx findings` |
| Find the lines of a finding again | `check` in [`crates/nyx-review/src/source.rs`](../crates/nyx-review/src/source.rs), with what is compared from [`crates/nyx-review/src/sides.rs`](../crates/nyx-review/src/sides.rs) | `Findings::take_answer` in [`src/gitpanel/findings/reading.rs`](../src/gitpanel/findings/reading.rs) takes what a job read | It only reads, also of GitHub, which is asked in a job of its own (`Findings::ask_ends`) that no diff waits for. Lines that are elsewhere now are offered (`moved.rs`), never followed: the person moves a finding | `cargo test --locked -p nyx-review`, `cargo test --locked -p nyx --test review_cli` and `cargo test --locked -p nyx --bin nyx findings` |
| Follow a finding into the editor, and go back | `App::follow_finding` in [`src/app/following.rs`](../src/app/following.rs); the lines it asks for are a `Show` of [`crates/nyx-edit/src/reviewed.rs`](../crates/nyx-edit/src/reviewed.rs) | `Following` keeps where the person was and what each editor was asked. Only the editor decides whether its text has the lines (`Editor::show`), and says so in a user variable | `tell` writes to no pane but NyX's own editor. The mark is no edit: it changes neither the text nor what undo does. What the panel that just read knows to be lost is marked nowhere (`App::unmark_lost`). On the way back the panel follows the pane first, then its page is put back | `cargo test --locked -p nyx --bin nyx following` and `cargo test --locked -p nyx-edit reviewed` |

Some of this is still shared:

- **Panes.** `App` holds the windows, the panes and their views in maps of its
  own. Numbers and closing have one owner each, but each method that opens a
  pane puts it into `App::panes` and a `Tree` itself.
- **Git status.** `src/git.rs` and `crates/nyx-git` each run `git status` and
  parse it, and share no code. The first asks often and for little, for the
  status line and the marks in the sidebar; the second reads all that the panel
  shows. When one finds other files, it has the other look again
  (`App::git_result`, `Panel::deliver`).
- **Replies to `nyx web`.** `App::web_effects` passes them to `Tickets` while
  the page is there, `Teardown::leave` when it goes. `App::exiting` does neither:
  after a quit `nyx web` says that NyX is not running.

## The parts

NyX is its own code from top to bottom. The workspace is the app, `nyx` in
`src/`, and nine crates in `crates/`, which are the first nine parts below.
The engine has no dependencies and no `unsafe`. There is no plugin system, no
scripting language and no settings UI to maintain.

- **Engine.** `crates/nyx-vt` is the terminal: a table-driven parser, a ring
  of 16-byte cells with scrollback and reflow, selection, and a damage list
  that tells the renderer which rows changed. It depends only on the standard
  library.
- **Shell I/O.** `crates/nyx-pty` starts the shell and moves bytes: one thread
  reads the pty into a lock-free buffer, another feeds the engine. The thread
  that reads also sets the size of the pty, and notes how much it had read by
  then. That much is parsed at the old size, then the grid is resized, then
  comes what is read later. So output that waits in the buffer keeps its layout.
  What the shell had written but nobody had read yet, and what it writes until
  it notices the new size, is still laid out for the old size and parsed at the
  new one. A prompt the shell marks (OSC 133 `A`) is cleared rather than
  rewrapped on a width change, so the shell's own redraw lands where the prompt
  started; earlier, finished prompts keep a right-aligned part at the right edge.
- **Images.** `crates/nyx-images` implements the kitty and iTerm2 image
  protocols on top of the engine, decodes off the main thread and keeps images
  attached to their text when lines rewrap.
- **Editor.** `crates/nyx-edit` is `nyx edit`, a text editor that runs in a
  terminal pane.
- **Git.** `crates/nyx-git` runs `git` and `gh` for the Git panel and parses
  what they print.
- **Chromium.** `crates/nyx-sight` starts a Chromium browser for the pages that
  WebKit does not draw, drives it over pipes and reports what changed in a page.
- **Voice.** `crates/nyx-voice` turns speech into text while it is spoken.
- **Reviews.** `crates/nyx-review` keeps what coding agents found in the code:
  who may say what, where the lines of a finding are now, which findings are
  probably the same, and the text of a request to repair them. It draws nothing,
  and only reads, through `nyx-git`.
- **Remote.** `crates/nyx-remote` pairs a phone and talks to it: the code, the
  encrypted channel, and both ends, so the phone runs the same code. It knows no
  pane; `src/remote/` and `src/app/remote/` give it those. See
  [the remote](remote.md).
- **Renderer.** `src/render.rs` draws with wgpu on Metal: an instanced
  rounded-rectangle pipeline for the chrome and a glyph atlas for text, with
  rows cached by content so an unchanged line costs nothing.
- **Chrome.** `src/ui.rs` is a pure function from window state to rectangles,
  labels and hit regions, which keeps it easy to test.
- **Pilot.** `src/pilot.rs` and `src/pilot/` hold a draft and what it points at,
  and the rules for both, without a window or an agent. `src/app/pilot/` gives
  them the panes, `src/ui/pilotbar.rs` draws the strip and the marks, and
  `assets/pilot.js` looks into a page, and `assets/follow.js` says when something
  there may have moved. What it does for you is in [pilot.md](pilot.md). `pilot_scenario` in the tests goes the whole way, from
  a pick to an agent's mark.
- **Startup.** `src/startup.rs` spawns the shell first and loads fonts and the
  GPU device in parallel.

### What may build on reviews

`crates/nyx-review/src/origin.rs` has two interfaces for other parts of NyX.
The mark on a finding needs neither: the page that shows knows its lines.

- **Findings from elsewhere, such as a failed run in a browser.** Whoever has some
  implements `Source`: the name shown as the reviewer, a line that says what they
  are of ("browser run 12"), and the findings, with what shows them (the step, the
  end of a log) as text in `evidence`, at most 16 KB. It publishes them as an agent
  does: a review started with `Origin::Run` and that line, or a contributor's token
  for one there is; `source::bind` to tie each to the code; then `Service::handle`.
  The panel needs nothing for it: it shows the origin on the card. All limits and
  checks hold. The results of [Browser Swarm](browser-swarm.md#from-a-failure-to-a-repair)
  are such a source (`swarm::Results`). They are read from their file and nothing else: the
  review does not know the swarm, and the swarm does not know the review.
- **Trying a finding of a run again.** `Review::check_of` gives the task, the assertion
  and the attempt it failed in first, and `proof::how` says in words how it is checked. That
  is text and names: whoever opens a page for it asks for a session of their own.
- **Pointing at a finding and speaking of it.** `Review::target` gives a `Target`
  for a location of a finding: the ids of the review and the finding, the reviewer,
  the top folder of the repository, the path, the side of the diff, the lines,
  whether they are there now, and a sentence or two to say. Whoever takes it has to
  look at `now` first: unless it is `Resolution::Resolved`, something else is at
  that place, and nothing may be pointed at. A `Target` is a copy and changes
  nothing. What the person then wants done goes through `Service`, like a key in the
  panel.

## Development

```sh
cargo test --release --workspace     # the app and all crates
cargo clippy --release --all-targets --workspace
```

`tests/event_loop.rs` runs the reader and parser threads against a real pty.
The engine has its own suite in `crates/nyx-vt/tests`, including a
differential test that replays random input through a reference
implementation and compares the screens.

The app icon is drawn by `scripts/make-icon.swift`; run
`swift scripts/make-icon.swift` from the project root to regenerate it. The
design boards the interface was built from are in [`design/`](../design).

---

[Back to the README](../README.md)
