//! How much of everything is taken. What comes over the network is never
//! trusted, so each of these is checked before anything is kept or allocated.

/// The version of the protocol. It is in the preamble, so a Mac tells a phone
/// of another version so before anything else is said.
pub const PROTOCOL: u8 = 1;

/// Most bytes of one message, either way.
pub const MAX_MESSAGE: usize = 4 * 1024 * 1024;
/// Most bytes of what a phone says before it is known: its name as it is
/// paired, or its `hello`.
pub(crate) const MAX_FIRST: usize = 4 * 1024;

/// Most connections at once.
pub const MAX_PEERS: usize = 8;
/// Most of them that have not proved yet who they are.
pub const MAX_STRANGERS: usize = 4;
/// Most of them from one device. A phone that changed networks leaves dead
/// ones behind; its new one closes the oldest.
pub const MAX_PER_DEVICE: usize = 3;

/// How many wrong tries make a code void.
pub const MAX_FAILURES: u32 = 3;
/// How many wrong tries there may be in [`TRIES_IN`], whatever codes they were for.
/// Then nobody pairs until the first of them is that long ago.
pub const MAX_TRIES: usize = 12;
/// See [`MAX_TRIES`].
pub const TRIES_IN: std::time::Duration = std::time::Duration::from_secs(600);

/// Most messages that wait to be sent on one connection. The workspace is not
/// among them: only the newest of it ever waits.
pub(crate) const MAX_WAITING: usize = 64;
/// Most bytes of them. Pictures and diffs are large, and a phone that asks for
/// many and reads none would have the Mac keep them all.
pub(crate) const MAX_WAITING_BYTES: usize = 32 * 1024 * 1024;

/// Most panes that one connection has open at once.
pub const MAX_TERMS: usize = 8;
/// Most lines of history in one reply.
pub const MAX_HISTORY: u32 = 500;
/// Most bytes of text that is typed at once.
pub const MAX_TYPED: usize = 4 * 1024;
/// Most bytes of text that is pasted at once.
pub const MAX_PASTED: usize = 256 * 1024;
/// Most columns, and most rows, that a phone may give a terminal.
pub const MAX_SIDE: u32 = 1000;

/// Most pictures that are told of in one screen, or in one reply with history.
pub const MAX_TERM_PICTURES: usize = 100;
/// Most bytes of the id of one. A picture with a longer one is not told of.
pub const MAX_PICTURE_ID: usize = 128;

/// Most conversations that one connection has open at once. There are more than
/// of terminals, as a phone reads along with every agent that waits.
pub const MAX_AGENTS: usize = 32;
/// Most conversations of subagents one phone has open at once, beside those.
pub const MAX_AGENT_SUBS: usize = 8;
/// Most commands of an agent that are sent.
pub const MAX_COMMANDS: usize = 500;
/// Most characters of the name of one, and of each other text of it.
pub const MAX_COMMAND_NAME: usize = 120;
pub const MAX_COMMAND_WORDS: usize = 200;
/// Most limits of one agent that are told of, and most bytes of what one is for and of the
/// name of a subscription.
pub const MAX_USAGE_WINDOWS: usize = 32;
pub const MAX_USAGE_WORDS: usize = 200;
/// Most items of a conversation that are sent at once: those of an open one,
/// and those in one reply.
pub const MAX_AGENT_ITEMS: usize = 200;
/// Most bytes of them, as they are written.
pub(crate) const MAX_AGENT_BYTES: usize = 1024 * 1024;
/// Most bytes of what a person or an agent said at once. What is longer is cut
/// and ends with `…`.
pub const MAX_SAID: usize = 32 * 1024;
/// The same for a title, a note, or what else is a line or a few.
pub const MAX_LINE: usize = 4 * 1024;
/// Most options of a choice.
pub const MAX_OPTIONS: usize = 32;
/// Most models of one program that are offered for a new session.
pub const MAX_MODELS: usize = 64;
/// Most folders that are offered for one.
pub const MAX_FOLDERS: usize = 500;
/// Most folders with projects that are told of: those of the config file, and as many
/// that phones added.
pub const MAX_WORKSPACES: usize = 32;
/// Most bytes of the path of one, as a person types it.
pub const MAX_WORKSPACE_PATH: usize = 1024;
/// Most bytes of a name that only programs read, such as that of an item.
pub const MAX_ID: usize = 1024;
/// Most bytes of text for an agent.
pub const MAX_REPLY: usize = 64 * 1024;
/// Most bytes of what a command printed. The last ones are sent.
pub const MAX_OUTPUT: usize = 512 * 1024;
/// Most lines of a diff.
pub const MAX_DIFF_LINES: usize = 5000;
/// Most bytes of them, as they are written.
pub(crate) const MAX_DIFF_BYTES: usize = 1024 * 1024;

/// Most pictures of one item of a conversation.
pub const MAX_ITEM_PICTURES: usize = 32;
/// Most bytes of a picture. In a message they are base64, which makes 3 MiB of
/// them.
pub const MAX_PICTURE: usize = 3 * 1024 * 1024 / 4 * 3;
/// The largest that a phone may want the longest side of a picture, in pixels.
pub const MAX_PICTURE_SIDE: u32 = 8192;

/// Most things that one connection looks at at once.
pub const MAX_LOOKS: usize = 2;
/// Most of them for all connections together. What several look at counts once.
pub const MAX_LOOKS_IN_ALL: usize = 4;
/// Most things that are offered to be looked at.
pub const MAX_OFFERS: usize = 200;
/// How long after a shot the next one is taken, in milliseconds, when a phone
/// does not say.
pub const LOOK_EVERY: u32 = 2000;
/// The longest that a phone can say.
pub const MAX_LOOK_EVERY: u32 = 60 * 60 * 1000;
/// The farthest that is scrolled at once, as many times the picture.
pub const MAX_SCROLL: f64 = 10.0;

/// Most notes that are kept. The newest are.
pub const MAX_NOTES: usize = 20;
/// Most bytes of the picture of a note, as it is given.
pub const MAX_NOTE_PICTURE: usize = 20 * 1024 * 1024;
/// Most bytes of all of them together.
pub const MAX_NOTE_BYTES: usize = 64 * 1024 * 1024;

/// Most topics that one connection watches at once, such as the status of a
/// repository.
pub const MAX_WATCHED: usize = 32;
/// Most repositories.
pub const MAX_REPOS: usize = 200;
/// Most files of a repository that are sent, or named in one request.
pub const MAX_FILES: usize = 5000;
/// Most files that one request discards.
pub const MAX_DISCARDS: usize = 1000;
/// Most bytes of a list, as it is written.
pub(crate) const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;
/// Most bytes of a path, and of the name of a repository.
pub const MAX_PATH: usize = 4 * 1024;
/// Most bytes of what git or a hook printed. The last ones are sent.
pub const MAX_WORDS: usize = 64 * 1024;
/// Most reviews. The newest are sent.
pub const MAX_REVIEWS: usize = 50;
/// Most findings of a review, and most that are named in one request.
pub const MAX_FINDINGS: usize = 500;
/// Most Councils of the list, and most bytes of a line of it. Those of
/// `nyx-council` have less than 300.
pub const MAX_COUNCILS: usize = 50;
pub(crate) const MAX_COUNCIL_ENTRY: usize = 1024;
/// Most bytes of a whole Council. Those of `nyx-council` have less than 40,000.
pub const MAX_COUNCIL: usize = 64 * 1024;
/// Most turns of a discussion in one reply, and most bytes of them.
pub const MAX_COUNCIL_TURNS: u32 = 20;
pub(crate) const MAX_COUNCIL_TURNS_BYTES: usize = 1024 * 1024;
/// Most bytes of a piece of a long text.
pub const MAX_COUNCIL_PIECE: u32 = 64 * 1024;
/// Most bytes of a name in a Council, and of that of an act.
pub const MAX_COUNCIL_ID: usize = 80;
/// Most acts that a phone keeps because it does not know what came of them, and
/// how long the Mac still takes one, in milliseconds.
pub const MAX_COUNCIL_TAPS: usize = 32;
pub const COUNCIL_TAP_LASTS: u64 = 24 * 60 * 60 * 1000;
/// Most agents that a request can go to, and most reviewers of a review.
pub const MAX_TARGETS: usize = 100;
/// Most requests that take long under way for one connection. Those that start a session
/// are counted apart from the others, here and for all connections together.
pub const MAX_ERRANDS: usize = 4;
/// Most of them for all connections together, those that are gone too: what a
/// phone began before it went may still have to end.
pub const MAX_ERRANDS_IN_ALL: usize = 16;

/// Most bytes of a picture that a phone uploads.
pub const MAX_UPLOAD: usize = 12 * 1024 * 1024;
/// The same of any other file.
pub const MAX_UPLOAD_FILE: usize = 32 * 1024 * 1024;
/// Most bytes of either in one request. What else the phone asks for waits behind
/// it, so it is far less than a message may have.
pub const MAX_UPLOAD_CHUNK: usize = 512 * 1024;
/// Most uploads that one connection has under way.
pub const MAX_UPLOADS: usize = 2;
/// Most of them for all connections together.
pub const MAX_UPLOADS_IN_ALL: usize = 4;
/// Most files that go with one text for an agent, pictures among them.
pub const MAX_REPLY_FILES: usize = 4;

/// Longest name of a phone or of a Mac, in characters.
pub(crate) const MAX_NAME: usize = 64;

/// `name` as it is shown and stored: on one line, not longer than
/// [`MAX_NAME`], and `without` when nothing is left of it.
pub(crate) fn name(name: &str, without: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect();
    let cut: String = clean.trim().chars().take(MAX_NAME).collect();
    if cut.is_empty() { without.into() } else { cut }
}
