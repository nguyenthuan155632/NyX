# Browser

A web pane shows a web page in NyX, in a tab of its own or beside a
terminal. You browse in it as in any browser, and a program in a terminal
pane, such as a coding agent, can drive it while you watch.

Pages are shown by the system's WebKit, the engine of Safari. A page can be
shown by [Chrome](#chrome-pages) instead; what follows is about WebKit pages
where the two differ.

## Opening a page

- ⌘L opens a new tab with an empty page and the address ready to type. In
  NyX's editor ⌘L stays the editor's.
- The + of the web pages' tray in the [tab bar](shortcuts.md#tab-groups)
  does the same. The tray shows once the window has a web page tab; a page
  beside a terminal is part of the terminal's tab.
- ⌘-click a web link in a terminal, with `links = "nyx"` under `[browser]`
  in the [config](configuration.md). Without it the link opens in your
  default browser.
- ⌘-click a link in a page: it opens in a tab behind the one you read. A
  link that asks for a window of its own opens in front.
- ⌥⌘L opens a page in [Chrome](#chrome-pages).
- ⌥⌘N opens a [private tab](#private-tabs).
- ⇧⌘L opens an empty page to the right of the focused pane, in the same tab,
  with the address ready to type. In a tab that has a page beside a terminal
  it hides the page instead, and shows it again.
  The **Web ⇧⌘L** chip in the title bar does the same.
- The [menu](shortcuts.md) in the title bar has all of these.
- `nyx web open ADDRESS` in a terminal opens the page to the right of that
  terminal, for the program that ran it (see [Agents](#agents)).

The session keeps web pages: after a restart they load again where they
were, with the pages to go back and forward to and how far you had
scrolled, and with you driving. What a page made itself, such as a PDF it
showed you, is gone by then: a page says so, and ⌘[ goes back to the one that
made it. Private tabs are not kept.

A right-click on a page or a link has NyX's own entries too: open the link
in a new tab, copy the page's address, print, view the source, inspect. **Save
Image** and **Download Linked File** put a [download](#downloads) in your
Downloads folder. A PDF
has WebKit's own menu, without them; the keys work there too.

A mail or phone link you click opens in your mail or phone app. Links to other
apps do not open; the line under the page says so.

## The address row

From left to right: back, forward, reload, what draws the page, the address, a shield, a star, a
button that makes the pane fill its tab, one that opens the page in your
default browser, and a ✕ that closes the page. The ✕ closes that page whichever
pane has the focus, and a terminal beside it stays as it is. The shield says whether [ads](#ads) are blocked on the
site, the star whether the page is a [bookmark](#bookmarks). The site's name is in bold. When
the row is short the path goes first, then the start of a long site name;
its end, which says whose site it is, always stays. Before the address gets
too short the name of the engine goes, then the shield, then the star, then the button for a bigger pane.
A narrow pane keeps only the address and the ✕.

**WebKit** or **Chrome** says what draws this page. Click it to show this page
in the other one: its address loads again there, with the logins of that one,
and what was typed into it or came before it is gone. A private page stays in
WebKit. Where agents open their next pages is ⌥⌘E.

The icon before the address is a lock for a page that came over https with
a certificate your Mac trusts, a server for a page on this Mac, and a globe
for anything else.

Click the address or press ⌘L to edit it, ↩ to go there, Esc to leave it as
it was. What you type is taken like this:

| You type | It opens |
|---|---|
| A whole address, `https://…` or `http://…` | That address |
| A site, `docs.rs/wgpu` | The site over `https://` |
| `localhost:3000` | That port of this Mac, over `http://` |
| Anything else | A web search for it (`search` under `[browser]` in the [config](configuration.md)) |

While you type, pages from your bookmarks and your history that match show
under the row. ↓ and ↑ choose one and ↩ opens it, or click it. ↩ with none
chosen opens what you typed.

An address can be up to 2,048 characters long. ⌘C copies the address while
all of it is selected, as it is after ⌘L, and ⌘X cuts it.

The line under the page says whether it is loading and who drives it.

## Keys

In a web pane with the focus, also while its address is edited. What NyX
does not take goes to the page, such as ⌘C, ⌘V and ⌘Z. ⌘F is NyX's, so a
page's own search opens only from the page. So is ⇧⌘P, for [Pilot](pilot.md): an
app in a page that uses it, as some editors do for their list of commands, does
not get it.

| Keys | Action |
|---|---|
| ⌘L | Edit the address (elsewhere: a new web page) |
| ⌘W | Close the page. With the focus in a terminal it closes that instead |
| ⌘R | Load the page again |
| ⌘. | Stop loading, when no agent has a page in the window |
| ⌘[ / ⌘] | Back / forward |
| ⌥⌘O | Open the page in your default browser |
| ⌘= / ⌘− / ⌘0 | Zoom in / out / back to 100% |
| ⌘F | Search the page |
| ⌘G / ⇧⌘G | Next / previous match, while the search is open |
| ⌥⌘B | Bookmark the page, or take the bookmark away |
| ⌥⌘U | The page's source |
| ⌥⌘I | WebKit's inspector |
| ⌥⌘P | [Print](#printing) the page |
| ⇧⌘↩ | The pane over its whole tab, and back |
| Esc | Close the search, else put a pane that fills its tab back; else it goes to the page |

While an input method composes text in the page, Esc is the input method's.

While a prompt is open and the web pane has the focus:

| Keys | Action |
|---|---|
| ⌘↩ | Allow once |
| ⇧⌘↩ | Always allow this site |
| ⌘⌫ | Don't allow |

While you edit the address these keys are the address's, and the buttons
show them dimmed: ⌥⌘. or Esc leaves the address first.

While a page's own [message or question](#messages-of-a-page) shows, ↩ is
**OK** and Esc is **Cancel**. When the address, the search or a list has the
keys, ⌥⌘. gives them to the message.

From any pane of the window:

| Keys | Action |
|---|---|
| ⌘. | Take over |
| ⇧⌘. | Hand back |
| ⌥⌘. | Go to the prompt or message |
| ⌘Y | History |
| ⇧⌘B | Bookmarks |
| ⇧⌘J | Downloads |
| ⌥⌘N | A new private tab |
| ⇧⌘S | The [browser workers](browser-swarm.md#the-list-of-workers) |
| ⇧⌘L | Hide the pages beside the tab's terminals, and show them again; with none there, open one |

⌘. takes over the page in the focused pane when an agent drives it, else the
one that waits for your answer, else one an agent drives.

⌘T, ⌘W, ⌘1 – ⌘9 and the other window and tab shortcuts work as usual.

While a page has the [whole screen](#the-whole-screen) all keys are the
page's, and Esc leaves it.

The zoom is kept for each site and is there again the next time you open it.
What you zoom with two fingers on the trackpad is not; ⌘0 undoes that too.

A pane that fills its tab goes back by itself when another pane gets the
focus, and when an agent opens an address in a pane behind it. The panes
behind it go on running.

⇧⌘L hides all web panes of the tab, and the other panes get their room. The
pages go on running, and an agent goes on driving them. Pressed in a page, it
gives the focus to the terminal that drives the page, or else to a pane next
to it. ⇧⌘L again brings them back where they were, at the same size. They also
come back by themselves when one of them gets the focus, as with ⌥⌘. or ⌘Y,
when an agent opens an address in the tab, and when a page begins to wait for
your answer. A page you hide while it waits stays hidden, and the tab goes on
saying **Needs you**. A tab with web pages only has nothing to hide them for: its
**Web** chip is dim then, and the key does nothing.
After a restart all panes show.

## The whole screen

A page's own fullscreen button, such as a video's, gives it the whole screen
after a click or a key of yours in the page. Esc or the page's button brings it
back into its pane. So do a message of the page, a question about your camera,
your microphone or your location, a button to choose a file, and another
address.

A page an agent drives does not get it, and gives it back when an agent starts
to drive. A page that loaded while an agent drove has no such button after
**Take over** until you load it again (⌘R).

## History

⌘Y lists the pages you and your agents opened, by day, in the web pane in
place of its page. A page an agent opened says so. Type to filter, ↑ ↓
PageUp PageDown or the wheel to move, ↩ or a click to open one, ⌘⌫ to
remove the chosen one, Esc or ⌘Y to close. With the focus in a terminal the
list opens in the tab's web pane, or in a new one.

NyX keeps the last 20,000 pages. A page whose address changes without
loading, as some web apps do it, is there once, at the address that loaded.

**Clear…** in the list asks what to clear: the history, cookies and what
sites stored (that signs you out everywhere), and the cache. With
`agent_profile = "separate"` a box adds the agents' cookies and cache.
Another box deletes the [Chrome profile](#the-chrome-profile), once there is one. Pages
that are open stay open, and can still go back. In a pane too small to ask,
the line at its bottom says to make it bigger. When the history cannot be
removed from the disk, the status bar says so, and NyX tries again with your
next page and when it quits.

History, bookmarks, the list of downloads and what is set for each site are
files only your user can read, in NyX's data folder. When several NyX run at once, the first one
writes them; what you do in the others is not kept, and a history cleared
there is still on disk.

## Bookmarks

⌥⌘B or the star keeps the page you are on, and takes it out again. ⇧⌘B
lists the bookmarks; its keys are those of the history. (⌘D splits the pane,
as everywhere in NyX.)

They are in `bookmarks.json`. If that file is damaged, NyX starts a new one and
keeps the old one beside it as `bookmarks.json.broken`, the next as
`bookmarks.json.broken-2` and so on. A file that cannot be read stays as it is.
Until it can be, what you add is only in the running NyX, and the status bar
says that it is not saved. Then it comes after the ones in the file.

There is room for 5,000. When they are full no more are added, but none is ever
dropped: if those of a file read late and your new ones are more than that, all
are kept, and the status bar says so.

## Find in page

⌘F opens a field under the address row and searches as you type. ↩ or ⌘G
goes to the next match, ⇧↩ or ⇧⌘G to the one before. The count is left out
where NyX cannot tell it, and stops at `10000+`. Esc closes the field and
clears the marks, except in a frame of another site; the caret is back where
you were writing. Click the page to use it with the search open. ⇧⌘G shows the
[Git panel](git.md) again once the search is closed.

## Downloads

A file you download goes straight to your Downloads folder. If its name is
taken there, it gets a number, as in `report (2).pdf`; nothing is ever
overwritten. A band under the page shows how far each download is, with
**Cancel**, and **Show in Finder** once the file is there. The × clears the
band; what is still on its way goes on, and shows again when it is done.
Closing the tab does not stop a download, but it does stop those of a
[Chrome page](#chrome-pages). Quitting NyX does, and the part
that was there is removed.

A page may send one file without a click of yours. For another one you are
asked: **Don't allow** or **Allow once**. A click in the page, or Return or
Space, counts for the next download that begins only, and for five seconds, so
a page cannot fill the folder from one click. A slow server does not use that
time up, and a file you clicked for stays yours when an agent starts to drive
before it is there. A
file that an agent's click led to is asked about, also when it comes after
you took over. A server that has not answered yet when the page changes hands
is an exception to both: see the
[known limits](#a-pane-that-held-a-page-of-yours). A frame of another site is asked about from its first file on.
After **Don't allow**, or 20 files without a click, the page is refused more
of them, and the line under the page says so once. One you click for is
always saved, and so is one you choose with **Save Image** or **Download Linked
File** in the page's menu.

When an [agent](#agents) drives the page, you are asked first, also about one
you choose in the menu.

⇧⌘J lists the last 1,000 downloads, by day. Its keys are those of the
history: ↩ or a click opens the file in its app, ⌘⌫ takes the entry off the
list and leaves the file where it is. **Show in Finder** is in the chosen row
and in the one under the pointer,
**Clear** empties the list, and a file you moved or deleted is shown as gone.

What a private tab downloads is kept in the Downloads folder but not in the
list.

## Camera, microphone and location

When a page wants to use your camera or your microphone, or to know where you
are, it waits for your answer in a prompt over the page:

- **Don't allow** refuses, and the page is not asked about again until it
  goes to another page. Nothing is stored.
- **Allow once** allows this one request.
- **Always allow this site** is remembered for the site and what it asked
  for, also after a restart. An agent that opens the site later gets it too.

macOS asks as well, the first time NyX itself uses one of them. A private tab
asks every time and has no **Always**. While an agent drives, the question is
still yours; the agent's work goes on meanwhile. Your answer other than **Allow
once** also goes for the same question already in line.

To forget a site's answer, quit NyX and delete the site's entry in
`site-permissions.json` in NyX's data folder,
`~/Library/Application Support/Nyx`. The entry also holds whether its ads are
blocked and its zoom.

A page that asks to send notifications is always refused, without a prompt.

## Messages of a page

A page can put up a message, a question, or a question with a field to type
in. It shows in a band over the page, with the name of the site, and the page
stands still until you answer: ↩ or **OK**, Esc or **Cancel**. ↩ counts only
after half a second, so that one you meant for the page does not answer.

From the second one of a page on there is a box, **Stop this page asking**.
With it ticked, your answer is the last you have to give: the rest are
answered with Cancel until another page loads; a page that fails to load, or
is not loaded again, does not count. Going to another address or
reloading cancels what is open too.

A page that has something you typed can want to be asked before it is left.
**Leave this page?** then shows in the same band, in NyX's words: ↩ or
**Leave** goes on, Esc or **Stay** keeps the page as it is. It comes when you
go to another address, reload, or go back or forward, and when the page goes
off by itself. The page is left without the question while an agent drives
it, after **Stop this page asking**, and in a pane too small to ask in.
A part of the page can have it asked too, and then only that part stays or
goes.

A page that keeps going off by itself has the box **Stop this page asking**
here as well. Tick it with **Stay** and the page no longer leaves by itself,
nor by a link you click in it or by something it made and shows you; the line
under the page says so. An address you type, back, forward and reload then
leave it without the question. A page that goes off many times a second can
still get in the way of that: do it again, or close its tab.

A long message is cut after eight lines, or fewer in a small pane, and ends
with "…". A page in a tab you do not see waits, and its tab says
**Needs you**. In a pane with no room for the buttons and one line of the
message, it is answered with Cancel, or the page is left.

## Files for a page

A page's button to choose a file opens the system's panel over the window.
The page gets the files you choose there and nothing else.

An agent cannot open that panel. It can name files with a click, and you are
asked before the click is made: the prompt shows the whole path of each file,
with links followed, and the site. The page gets them if it asks for files
because of that click, once. They are dropped when the step ends, when the page
goes on to another and when you take over, and a frame of another site never
gets them. If the page asks and the agent named none, or the page wants a
folder, the page gets nothing and the agent is told; you can take over and press
the button yourself.

## Printing

⌥⌘P opens the system's print panel for the page in the focused web pane, as
does **Print** in the page's menu. Not while an agent drives the page. (⌘P is
the [file finder](finder.md) everywhere in NyX, and ⌥⌘P belongs to the
[Git panel](git.md) while that has the keys.)

A page's own Print button opens the same panel, for the page or for the part of
it that asked. The page stands still until the panel is gone. It may do that
once for each click of yours in the page, or Return or Space, and for five
seconds; a page your click opened may do it once without another. Else nothing opens and
the line under the page says so: ⌥⌘P prints it. The same goes for a page in a
tab you do not see and for a pane too small for a page's
[messages](#messages-of-a-page). While an agent drives, nothing opens and the
agent is told.

## Private tabs

⌥⌘N opens one. The first starts signed in nowhere. Private tabs open at the
same time share their cookies, which are gone when the last of them closes.
NyX writes down nothing of it: it is not in the history, not in
the session, and what you set for a site in it (zoom, ads) counts for that
tab only. The address row and the tab say **Private**. A tab opened from a
private page is private too.

A bookmark you add there is kept, as you asked for it, and so is a file you
download. The source of a
private page cannot be shown, because that needs a file. A private tab hides
nothing from the sites themselves or from your network.

## Ads

Pages do not load anything from some 600 hosts known for ads and tracking.
This only stops requests: an empty space may stay, and ads a site serves
itself still show. If a site does not work, click the shield: its page loads
again without blocking, and NyX remembers that for the site. `block_ads =
false` in the [config](configuration.md) turns it off for all.

The first page opened after an update may load before the list is ready.

## Source and inspector

⌥⌘U opens the page's HTML, as it is now, in NyX's editor in a new tab. It is
a copy in NyX's cache folder that only your user can read; changing it
changes nothing on the page, and it is deleted after about a week, when you
next look at a source.

⌥⌘I opens WebKit's inspector in a window of its own; docked into NyX's
window it goes back to its own at once. It does not open while an agent
drives the page: take over first. One that is open closes when an agent
starts to drive. If WebKit opens none, the status line says so.

## Logins

A page you open keeps you signed in: its cookies are still there the next
time NyX starts. They are NyX's own, not those of your other browsers, so
you sign in to a site once more here.

A login a site keeps only "until the browser closes" is gone when NyX quits:
WebKit drops cookies that have no end date. So some sites ask you to sign in
again after a restart, unless you tick their "Keep me signed in".

**A page an agent opens has your logins.** On a site you are signed in to,
the agent is you: once that site is allowed it can read what you can read
there, such as your mail, and click what you can click. NyX asks before the
agent goes to another site, submits a form or types a password, but **the
first site an agent opens is not asked about**, and reading a page, or a click
or a key that does none of that, never is. Text on a page can also
mislead an agent into doing something you did not ask for. So let agents
work on sites where that is acceptable, sign out of the others, or keep the
logins apart:

```toml
[browser]
agent_profile = "separate"
```

Then the pages agents open have logins of their own, shared among them and
never yours. If you sign in on such a page yourself, agents can use that
login. On macOS 14 and later those logins are kept too; on macOS 13 they are
gone when NyX quits.

No agent opens a private tab. The pages of a [Browser Swarm](browser-swarm.md#cookies-and-logins)
have the same logins as any page an agent opens, so `agent_profile` counts for them too. A
session that was made with `--isolated` or `--shared-auth` has neither yours nor those of the
agents: it starts with none, and what it signs in to is never on disk.

Some sites make a secret key and store it in the browser, for example to
encrypt messages. Such keys last only until NyX quits, on your pages and on
those of agents. A site that needs its key again may ask you to set it up
once more.

## Agents

An agent here is a program in a terminal pane that drives a page with
[`nyx web`](command-line.md#web-pages): it opens an address, reads the page
as text, clicks, types and presses keys. It names the things on the page by
references such as `e14`, and you see the same names.

It reads a long page in parts, one after the other. If the page changes
meanwhile so that the parts no longer fit together, it is told to start again.
It can also ask for less: the lines around a text, what changed since it was
last given the page, or only the main content
([how](command-line.md#read-only-some-of-the-page)). What it was given has a number,
so that it can say when it no longer has that.

It can send several steps [in one command](command-line.md#several-commands-in-one).
They run one after the other, and each is held to what a single one is: in a
WebKit page the batch ends at the first step that needs your answer. When
you take over it ends too. What had not run by then never does by itself.

It can keep steps that worked [as a workflow](command-line.md#workflows) and run
them again later in one command. The same holds for those: each step asks you
what it would ask alone, and one whose element is not there, is there twice, or
sends its form to another site than before is not done. What was typed is not
kept, nor what you allowed. The words that tell an element, such as the name in
its row, are; when they show something the agent typed, the flow is
[not saved](command-line.md#workflows).

Before it clicks or types it waits, for 2 seconds at most, until a person could
do the same there: the element is in view, not disabled, not covered and stands
still. After each thing it does it waits for what that started in the page, so
that it does not read a page that is half built, but not for what the page does
by itself all the time. It can also wait for a text it expects, until one is
gone, or until all of the page is silent. While it does, the bar says what it
waits for. It does nothing in the page then and asks you nothing, and taking
over ends it. What you allowed counts only from the moment the click lands.

It can press Return, Tab, Escape, Space, Backspace, Delete, the arrows, Page
Up, Page Down, Home and End, but no shortcuts: a key it presses goes only to
the page, never to NyX or a terminal. In WebKit the page can tell that it was not
you who pressed it, and some pages ignore such a key. In Chrome a click and a key
are like yours. What you do with the mouse in the page at that very moment comes
right after it, and a click waits for another command while you hold the mouse
down.

It can also scroll, take a picture of what shows with the references written on
it, and click a point of that picture, for what has no reference, such as a
map. The references are in the picture only, not on your page. A click at a
point asks you all that a click on a reference does, and is outlined and
labelled the same. It can rest the mouse on something, so that its menu opens,
drag a card, a slider or a line of a list, click twice, with the right button or
with a key held ([how](command-line.md#hovering-dragging-and-other-clicks)). You
are asked the same as for a click, and a right click opens no menu of NyX's or of
the system. Scrolling asks nothing, and counts as pressing Page Down does: after
it the page may send no form by itself. The same goes for a hover and a drag.

It can point at something on the page for you, such as where to sign in, with an
outline, an arrow and a few words
([how](command-line.md#web-pages)). That does nothing in the page and asks you
nothing.

So that it need not look at a whole page, it can take a picture of one element, a
reduced one, or one of only what changed, and have the words in a picture
recognised on this Mac. [Command line](command-line.md#see-only-what-you-need)
says in which order to try them, and [Driving a page](browser-benchmark.md) what that
saves beside whole screenshots, and where it does not. No picture is taken unless it asks. While it
waits for something in view to change (`nyx web wait --changed`), a page is looked at
about 8 times a second. In WebKit a picture is taken each time: a small one while
the page is still, which only tells that something changed, and a full one when it
did and for as long as it moves. For a pane of 1600 x 1000 on a sharp screen NyX
took about 4% of one core and WebKit's processes another 4% for a still page, and
9% and 11% for one with a small spinner. A Chrome page sends its picture by itself
when it changes, so a still one costs next to nothing. With a spinner in a page
nobody sees NyX took about 9%, and Chrome itself about 77%, as it goes on drawing the
page; a change there is told up to about 0.1 s later than in one that is seen. While
you see the page as well, Chrome draws it at its full pace.

A coding agent learns the command from [skills/nyx-web](../skills/nyx-web/SKILL.md);
[skills](../skills/README.md) says how to give it to one.

The page opens beside the agent's terminal, and the keys stay with the
terminal. The agent has that one page: the next address it opens goes in the
same pane. After a restart of NyX the page is yours, until an agent in a
terminal of the same tab opens an address: that goes in the same pane too, if
the page is of the engine agents use now ([WebKit or Chrome](#chrome-pages)), and
else in a new pane.

An agent that opens an address in a pane with a page of yours is not shown
yours. Until a page it may open is there, also when its address fails, turns
out to be a file or is refused by you, it is told that no page is open. It
cannot go back to your pages behind its first one either. This has
[known limits](#a-pane-that-held-a-page-of-yours).
**Hand back** gives it the page that is there, whatever it is.

### What you see

- **Who is driving.** A bar under the address names the program, the step it
  finished last and what it does now. The pane's outline is purple while an
  agent drives, orange while it waits for you, and mint while you drive. The
  tab says it too: the program's name, **Needs you** or **You**.
- **The last steps.** Three lines under the page, with the time and how each
  ended. A small pane shows one line, or none.
- **The mark on the page.** What the agent clicks is outlined and labelled, as
  in `Click e14`, for 0.8 seconds. So is what gets a key, as in
  `Press Return in e4`. Of a drag both ends are outlined. The click or the key
  lands at once, so the mark goes sooner when it leads to another page.
- **What the agent points at.** A blue-green outline with an arrow and words in a
  light box, which always begin with `Agent:`. The words are the agent's, not NyX's,
  and NyX never asks you anything that way. It stays until you click there or the
  agent takes it away, also while you have the page.

The marks on the page are a convenience: a page can draw something that
looks the same. The bars of NyX, above and under the page, are what to
trust, as no page can draw there.

When the tab that needs you is folded away in the tab bar, the chip or the
"+N" that hides it has an orange dot.

### What it must ask first

This is about WebKit pages. In [Chrome pages](#chrome-pages) an agent is not
stopped by any prompt.

| It wants to | The prompt shows |
|---|---|
| Open a new site | The link it follows, or that it opens an address, and the whole address |
| Submit a form | The button, or the field and the key, where the form is sent, and every field with its value, hidden ones included. A password is named, never shown |
| Type into a password field, or press a key there | How many characters or which key, into which field, on which site |
| Download a file | The file's name and the site it comes from |
| Give the page files | What it clicks, the whole path of each file, and the site |

- A new site is one other than the site the agent opened first, which is not
  asked about, whether you are signed in there or not. Pages on
  this Mac (`localhost`) never ask.
- **Don't allow** drops the step and tells the agent.
- **Allow once** lets this one step go on.
- **Always allow this site** is there for new sites only. It counts for
  every page agents drive, until NyX quits.
- Forms, passwords, downloads and files for a page ask every time. The agent is told where a
  file you allowed was saved.

Read the address before you allow it: the part after the `?` can carry text
from the page or the terminal to that site. When the pane is too small to
show all of an address, all that a form sends, or every path of the files a
page is to get, the prompt says how much
is missing and the only answer is **Don't allow**. Make the pane bigger and
the other answers appear.

If a form changes while you are being asked, it is not submitted. This is a
check, not a guarantee: a page can still change what it sends at the last
moment, as the button is pressed.

You are not asked about a form that the browser itself will not send, because a
field in it is empty or wrong: nothing goes out then, and the agent is told which.

A form the page sends by itself, with no button the agent asked you about,
is stopped while an agent drives, and the agent is told. Some sign-in pages
work that way: take over to get through them, then hand back.

One such form goes through without a question, as some sites check the
browser that way before they show anything: the first a page sends, to its own
site, when the agent has not clicked, typed or pressed a key in that page. If
the site's server sends it on to another site, or to another port, it is
stopped there.
The three lines under the page do not tell of a form that goes through.

Once an agent clicked a point in a frame of the page's own site, a form such a
frame sends by itself is stopped as well.

These pages may not send one, and theirs is stopped as above:

- a page that came from a form, whether you allowed that one or it went
  through by itself, and any page it goes on to by itself;
- a page with a form you are being asked about, or said no to;
- a page the agent went back or forward to.

What a page's own script sends in the background, without going to another
page, NyX cannot see, so it neither asks about it nor stops it.

While a prompt is open the agent can do nothing else on the page. A prompt
stays until you answer it or take over.

### Take over and hand back

**Take over** (⌘.) stops the agent at once: a command that has not reached the
page is dropped, and so is an open prompt. A click, a key or typing that is under
way is broken off where it can still be; the agent is told that it may or may not
have been done. A drag is called off: nothing is dropped, and no button stays
down. The page is yours, and every command of
the agent is told that you took over. Going to another page from
the address row while an agent drives takes over too, and so does opening
one from the history or the bookmarks. Searching the page, looking through
the lists, adding a bookmark or making the pane bigger does not: the agent
goes on.

**Hand back** (⇧⌘.) gives the page back. The agent is told which fields you
edited; the bar shows what it will be told before you do.

## Pointing at elements

With [NyX Pilot](pilot.md) open (⇧⌘P), the element under the pointer in a page is
outlined, and a click points at it. The page gets nothing of that, in either
engine: no press, no release, no click, no menu, no focus and no pointer over
it. A link, a button that sends a form or a check box does nothing. The wheel
still scrolls. Once the draft is with an agent, or Pilot is closed, the page
has the mouse again.

What is shared says what it is, what it is called and the site it is from, as
`web · button “Sign in” · https://app.example`, and then the words that show in
it, 1,000 characters at most.

- Of the address only the scheme, the host and the port are shared, never
  the path or what comes after it. A page inside the page has its own.
- With two elements pinned, each also has its size, padding, border, corner
  radius, colours and font size and weight as they were when you picked it, to
  tell them apart. For one alone they are left out.
- What is in a field is never shared, and is not even asked of the page: a
  field has its name only. For a password, a field that is hidden and text the
  page draws as dots, the request says that it is not shared.
- Of a private page only that you pointed at a part of it is shared: no role,
  no name, no text and no site. The outline and the agent's mark still show
  where it is.
- No picture is taken, and nothing else of the page is read out: not its
  source, other tabs, cookies or what the site keeps.

A page of another site inside the page, a canvas, a PDF, a picture opened by
itself and a part that the page closes to scripts cannot be looked into. Pilot
says so and picks nothing. Text you selected in the page before can be pointed
at instead, with a click on it. It is not there for a selection inside such a
part. The preview of a local file is not a page of the browser and cannot be
pointed at.

The outline goes where the element goes, and hides while that is scrolled out
of view, covered or in a tab that does not show. When the element leaves the
page, or the page is loaded again, left, gone back to or shown in the other
engine, the target is gone: another element that looks the same is never taken
for it. It is gone too once its kind, its name or the words in it are not those
you picked, as when a list puts another row in the same place, and also when the
words change by themselves, such as those of a clock. A picture is still the one
you picked when only its address changes, as one does under the pointer or once
it has loaded, and gone when the page puts another element in its place.

Following it costs a page that rests nothing: NyX looks again when something in
the page moves, scrolls or changes, and no oftener than the page is drawn. One
change is announced by nothing, a script that adds a rule to a style sheet which
hides or covers the element without moving it. The outline then stays until the
next thing that happens in the page or until you move the pointer in it.

An agent that got the request can put its mark on that element with
[`nyx pilot point`](command-line.md#pilot), and that is all it can do with it: the
page is not scrolled, read or clicked, and it gets no permission for `nyx web`. It
need not be the agent that drives the page, and the page stays with who has it.
Targets and marks stay as you take over and hand back. They are drawn by NyX over
the page and are not in it: `nyx web` does not read them, has them in no
screenshot and takes them for no change. The marks of `nyx web point` are other
ones, and work as before.

## Chrome pages

A web page can also be shown by Google Chrome (or Chromium, or Edge) that is
installed on this Mac. NyX starts a Chrome of its own, without a window, and
shows its picture in the pane. The address row says **Chrome**, where it has
the room.

- ⌥⌘L opens one in a new tab.
- `nyx web open --chrome ADDRESS` opens one for an agent.
- ⌥⌘E switches what agents get from a plain `nyx web open`, and the status bar
  says for six seconds which it is now. It is [`agent_engine`](configuration.md) in the config.

Only you move a page to the other engine, with the name in its address row. An
agent that asks for the other one gets a new pane, and the page it had is yours. When Chrome is not installed, or another NyX
uses the profile, the agent is told so and gets no WebKit page in its place.

### Agents are not asked about there

**In a Chrome page an agent opens any site, submits forms, types passwords,
downloads files and gives files to a page without a prompt.** The bar under
the address says so while it drives. In WebKit pages every prompt stays, whatever
`agent_engine` says. What still holds in Chrome pages, without a question:

- Only what the agent's own command causes counts. A download or a request
  for a file that the page starts by itself is refused, and the agent is told.
  A page gets only the files named with `--file`.
- Downloads go where the others go, and never over a file that is there.
- Camera, microphone, location, notifications and the like are refused, for
  you as well.
- Only web addresses open, also by a redirect, a script or a frame: not
  `file:`, not `chrome:`, not links to other apps such as `mailto:`, for you as
  well.
- A window the page opens comes in the same pane.
- A message or question of the page (alert, confirm, prompt) is answered with
  Cancel while an agent drives. Only a step that
  [says so itself](command-line.md#answering-a-question-of-a-chrome-page), with
  `--accept-dialog`, answers OK, for that one step. The agent is told what the page
  said and what the answer was. While you drive it is yours to answer.
- **Take over** and **Hand back** work as in any other page.

### The Chrome profile

All Chrome pages share one profile, yours and those of agents, also those of a
[Browser Swarm](browser-swarm.md#cookies-and-logins). Only sessions made with `--isolated` or
`--shared-auth` have logins of their own in the same Chrome, in memory. Sign in there once, and agents have that login the next time too. `agent_profile` cannot
split it. It is never the profile of your own Chrome, nothing is copied from
there, and the logins of your WebKit pages are not in it.

**Its cookies are not encrypted with your keychain.** NyX does not use the
keychain for it, so all that protects them is that the folder, `chrome` in
NyX's data folder, opens only for your user. Any program you run can read it.
Do not sign in there with accounts of value, such as your mail or your bank.

A login a site keeps only "until the browser closes" is gone when this Chrome
stops: when NyX quits, or a while after the last Chrome page closed. A download
that is under way when NyX quits is broken off and its part removed, and a Chrome
that does not answer is ended, so that NyX is gone within about 3 seconds. With
sessions of a swarm open in Chrome it takes about 2.

To delete the profile, choose **Clear…** in the [history](#history) and tick
**All of the Chrome profile, logins too**. Chrome stops for that, and all sessions of a
swarm in Chrome lose their logins with it. Only one NyX
at a time can use the profile.

### Limits

- It is drawn at most 60 times a second. A WebKit page keeps up with a screen that
  shows 120.
- A page zoomed above 100% looks soft: Chrome sends its live picture without
  the extra dots. `nyx web shot` is sharp.
- The panels a page opens for a date or a colour do not show.
- No printing, inspector, right-click menu, private tab, dragging of files or
  pinching. After a restart a page loads again at its address, without
  its history or how far you had scrolled.
- Some sites refuse this Chrome, as it says that it runs without a window.
- It costs more than a WebKit page: several hundred MB of memory, and
  processor time while the page moves. A page that is hidden is not pictured.
- If Chrome crashes the pane says so, and loading the page again starts it.

## When a page does not load

| Page | What it means |
|---|---|
| Nothing on port 3000 | No server runs at that port of this Mac. Start it, then **Try again** |
| … refused the connection | The site is there but does not answer |
| Can't find … | No site has that name. **Edit address** to check the spelling |
| You're offline | This Mac has no network. Pages on this Mac still open |
| This site can't prove who it is | Its certificate is expired or not trusted. **Go back** is the only button; an agent cannot pass it either |
| This page didn't load | Anything else, with the reason |

⌘R tries again on any of them.

A page that hangs is ended when you press ⌘R or go to another address, once it
has not answered for some seconds; what you typed in it is lost. If the page
seems to go on loading, do it again. Not while an agent drives: take over first.

A page that came from sending a form is not loaded again, by reload or by
going back to it: that would send the form a second time. NyX refuses
instead, for you and for an agent, and says so in the line under the page,
which stays as it is. ⌘L and ↩ load the address alone, without what the form
sent.

Reload does that by itself for a page that came from a form the site sent to
its own address before anybody clicked in it or pressed ↩ or Space there, as
sites do that check the browser first. Reload refuses as above if you clicked
during such a check, if you had gone back or forward to it, or if a form of
yours led there, as with a shop's "Processing…" page after you press Buy.

NyX cannot tell such a page from a check when a plain link or its address led
to it. Reload then loads that page again, and it may send its form a second
time. If what you see is a receipt or the like, do not reload it.

## Not there yet

- **Saved passwords.** Nothing is filled in for you.
- **Notifications.** A page that asks to send them is refused without asking
  you.
- **A question before a page is closed.** Closing its pane, tab or window, or
  quitting NyX, does not ask about what you typed in it.
- **Windows of a page's own.** One opens as a tab instead, or in the same
  pane while an agent drives. A page may open one for each click of yours;
  the line under the page says when it wanted more. Links you open as tabs
  yourself are not counted. A form that opens its answer in a new window
  is not sent, unless all it sends is in the address. What a page made itself,
  such as a PDF it shows you, opens in place of the page: ⌘[ goes back.
- **`window.close()`.** A page cannot close its tab.
- **Saving a video from the menu.** Only images and what a link leads to can be
  saved there.
- **File types a page accepts.** The panel for choosing files shows all of them,
  not only those the page takes.
- **Sites that ask for a password before any page (HTTP Basic).** NyX does not
  ask you for it: you see the server's refusal, which can be an empty page.

### A pane that held a page of yours

When an agent opens an address in a pane with a page of yours, NyX does not
always tell your page's doings from the agent's:

- **Your page loads again or goes on by itself.** If the page that comes is on
  a site the agent may open without a question, the agent can read and use it,
  though it did not open it. Those sites are this Mac (`localhost`), the first
  site it opened and the ones you always allow.
- **Pages ahead of the agent's.** If you had gone back before the agent came,
  the pages you left can still be ahead, and `nyx web forward` can go to one.
  Only to one on those same sites, or on the site of the page that is there:
  for any other you are asked.
- **Your page acts while the agent's address loads.** If it goes to another
  site or sends a file just then, you are asked as if the agent wanted it. The
  agent is told the name of that site, or the file's name and where it comes
  from, whatever site that is. If you allow it, the agent gets that page, or
  is told where the file was saved.

One more goes for any page an agent drives:

- **A slow file when the page changes hands.** If an agent's click leads to a
  file and you take over before its server answers, a click of yours in the
  page counts for that file when the answer comes within five seconds of it:
  the file is saved without a question. The other way round, a file you
  clicked for is asked about as the agent's if you hand back before its server
  answers.

If that matters for a page, close its pane before an agent works in that tab:
the agent then gets a new one.

---

[Back to the README](../README.md)
