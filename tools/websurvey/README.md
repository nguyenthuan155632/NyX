# websurvey

Opens some 56 public pages in WebKit, as NyX does, and compares what
`assets/page.js` reads of each with two things that know nothing of NyX:

- the words on the screen, as macOS recognises them in a picture of the page;
- what the page can be pressed at: links and controls, labels, what has the hand
  for a pointer, and what a script of the page listens on for the mouse.

Each page is read with the script of an earlier commit and with the one in the
folder, on the same load, so that what differs is not the page.

```sh
python3 tools/websurvey/run.py            # against the last commit
python3 tools/websurvey/run.py main       # against another one
```

It takes about a minute, and needs macOS, Python 3, `swiftc` and the network. No
cookie is kept, nothing is clicked and nothing is typed. The pages are in
`pages.txt`, one to a line.

## Reading it

- **a number of its own**: NyX gave it a reference, or something around it. One
  that has a reference only inside is not counted there, nor as one with none.
- **script, no sign**: a script listens there, but nothing shows it. Most only hold
  something else, so few of these are missing.
- **words seen that are read** goes by groups of three letters, so that a wrong
  letter in the recognised text does not count. The rest is mostly in pictures and
  in advertisements.

The pages change, and some refuse at times: compare the two columns of one run,
not two runs.
