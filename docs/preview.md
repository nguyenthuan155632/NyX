# Preview

NyX shows Markdown, images, HTML and CSV files as they are meant to be
seen, right in the pane, in a tab of the files' group.

| Kind | Files | Shown as |
|---|---|---|
| Markdown | `.md` `.markdown` `.mdown` `.mkd` | GitHub-flavoured: tables, task lists, footnotes, strikethrough, alerts (`> [!NOTE]`), links in plain text, code blocks highlighted like the [editor](editor.md) |
| Images | `.png` `.jpg` `.jpeg` `.gif` `.webp` `.bmp` `.ico` `.tiff` `.tif` `.heic` `.heif` `.avif` `.svg` | Centred and fitted to the pane, never blown up past their size; the name, pixel size and file size under them. Click to switch between fitted and actual size |
| HTML | `.html` `.htm` `.xhtml` | The page itself, as a browser would show it |
| CSV | `.csv` `.tsv` | A table: the header stays at the top, rows are numbered, numbers are right-aligned, long tables scroll both ways. The separator (`,` `;` or tab) is guessed. Long cells are cut with an ellipsis; hover one to read more of it |

Extensions are matched in any case (`README.MD`).

<p align="center">
  <img src="screenshots/preview-markdown.png" width="410" alt="A Markdown file shown as a page, with a heading, a paragraph and a table">
  <img src="screenshots/preview-csv.png" width="410" alt="A CSV file shown as a table with numbered rows and numbers aligned to the right">
</p>
<p align="center">
  <img src="screenshots/preview-html.png" width="410" alt="An HTML report shown as a browser would show it, with cards and a table">
  <img src="screenshots/preview-image.png" width="410" alt="An image fitted to the pane, with its name, pixel size and file size under it">
</p>

Markdown and CSV files may be UTF-8 (with or without a byte order mark)
or UTF-16, as Excel saves "Unicode text": a byte order mark says so, and
a file without one is taken for UTF-16 when it is mostly ASCII with a NUL
byte in every other place. Other bytes that are not UTF-8 show as `�`.
An HTML file is read by WebKit, which follows its own `<meta charset>`.

## Opening a preview

An image opens as a preview wherever you pick it: in the
[finder](finder.md), the [sidebar](sidebar.md), by ⌘-clicking its path, or
with `nyx preview FILE` ([command line](command-line.md)).

Markdown, HTML and CSV files open in the editor as usual. Then:

- ⌘⇧V shows the preview of the file in the focused pane, and goes back to
  the source. Esc goes back too.
- The chip at the top right of the pane says **Preview** over the source
  and **Source** over the preview; click it to switch.
- `nyx preview FILE` opens the file straight in its preview.
- With `open = "preview"` under `[preview]` in the
  [config](configuration.md), files from the finder, the sidebar and
  ⌘-click open in their preview. A file opened at a line (a ⌘-clicked
  `notes.md:12`, a match from the text search) still opens in the source.

A file's tag on its tab is drawn on a filled pill while it shows as a
preview. The session keeps previews: after a restart they are back.

## While a preview shows

The preview has the keys of the pane; nothing you type reaches the editor
under it.

| Keys | Action |
|---|---|
| ↑ / ↓ | Scroll a little |
| PageUp / PageDown, Space / ⇧Space | Scroll a page |
| Home / End, ⌘↑ / ⌘↓ | To the top / the bottom |
| ⌘C / ⌘A | Copy the text selected with the mouse / select all of it |
| ⌘= / ⌘− / ⌘0 | Zoom in / out / back to 100% |
| ⌘R | Load the file again |
| Esc or ⌘⇧V | Back to the source (an image has none: ⌘W closes it) |

⌘T, ⌘W, ⌘P, ⌘B, ⌘1 – ⌘9 and the other window and tab shortcuts work as
usual. ⌘F, ⌘V, ⌘S and ⌘Z do nothing over a preview. The mouse scrolls,
selects text and follows links in it.

A preview follows its file: saved in the editor, or changed by another
program, it shows the new text within a second and keeps where it was
scrolled, both ways, and an image keeps the size it was shown at. Saved
again while its page is still being made, the page being made is dropped
and the newest text is shown. Files are only looked at while a preview is
on screen in the window you are using. A preview whose view was let go
(see [Limits](#limits)) comes back where it was.

The mouse wheel over a preview scrolls the page; over the band around it
(the chip's row, the padding) it does nothing.

If an HTML page makes WebKit crash, it is loaded again, twice at most in
ten seconds; after that it shows **Preview stopped**, and ⌘R tries again.

⌘W over a preview whose file has unsaved changes goes back to the source
first, so the editor can ask what to do with them.

## Links

A link you click to a web page or a `mailto:` address opens in your
browser or mail app, as a ⌘-click does. In Markdown, a link to another file
in the same folder (or below it) opens that file in NyX; in an HTML page it
goes there in place. Anything else does nothing.

Only a click of yours counts: a link opens if the page follows it right
after you pressed or released the mouse in it (within 1.5 seconds), and one
click opens one link. A script that clicks links itself, or a page that
goes elsewhere on its own, opens nothing, and nothing opens outside NyX
more than once a second. "The same folder" is the folder as it is on disk:
a link through a symlink, or `..` past one, that leads outside it does
nothing.

## What a preview may do

Files are not always yours, so a preview is kept on a short leash:

- **No network.** Nothing is loaded from the internet: not an image, a font,
  a script, a tracking pixel or a WebSocket. Only files on this Mac are
  read, and only those in the file's folder and below it. For HTML files
  you trust, `network = true` under `[preview]` lets them load from the
  network.
- **No WebRTC.** Peer-to-peer connections would reach the network past
  the rules above, so they are off in every preview, also with
  `network = true`: WebKit's own switch turns them off, and an HTML file's
  frames have them taken away before their scripts run (without the
  network, WebSockets, server-sent events and beacons too).
- **Local images through NyX.** The pages NyX makes read no files
  themselves: their images (an image preview, `![](shot.png)` in Markdown)
  are handed to them by NyX. Each such address carries a key only this run
  of NyX can make, so a page gets only the images NyX put in it; an
  address written in the file, or changed, gets nothing. NyX serves only
  regular files in the file's folder or below it, after following
  symlinks and `..` (as they are when the file is opened, so swapping a
  symlink meanwhile changes nothing), named as images and holding an image
  (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF, HEIC/HEIF, AVIF, or SVG text), up
  to 256 MB each. It reads at most four at a time, and holds at most
  512 MB read and not yet shown. An image written as raw HTML
  (`<img src="shot.png">`) in Markdown does not show.
- **No scripts in the pages NyX makes.** Markdown, CSV and image previews
  run no JavaScript, even if the file holds some, and what a Markdown file
  writes as raw HTML cannot refresh the page, load frames or send forms.
- **HTML files run their scripts, inside the page.** They cannot open
  windows, download files, ask for files, the camera, the microphone or your
  location, or show alerts, and they cannot go to other pages on their own:
  without a click, a page may only load itself again or move to an anchor
  in it (its frames may load other files of the folder).
- **Nothing is kept.** Cookies and storage last only while NyX runs.
- **No menu, no dragging.** There is no context menu, and an image cannot be
  dragged out of a preview.

Previews use the system's WebKit, the engine of Safari. It is loaded the
first time a preview is shown, never when NyX starts.

## Limits

- CSV files up to 256 MB. Shown: the first 5,000 rows and 200 columns, and
  50,000 cells in all (a table 100 columns wide shows its first 500 rows),
  with up to 1 MB of cell text; a cell shows its first 256 characters and
  its tooltip the first 2,000. A line under the table says what was left
  out ("Showing the first 5,000 of 81,220 rows"); the rows past those shown
  are counted, not read.
- Markdown files up to 8 MB. Code blocks are highlighted for their first
  256 KB in all; past that they show as plain text.
- At most 8 previews are kept ready at once; one that has not been on screen
  for the longest is made again when you come back to it.

---

[Back to the README](../README.md)
