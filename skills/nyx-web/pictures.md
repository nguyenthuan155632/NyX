# Pictures and points

Read [SKILL.md](SKILL.md) first: the rules there hold here too.

In what order to look is in SKILL.md: text first.

```sh
nyx web read --ocr [REF]    # the words in the picture of what is in view, or of one element
nyx web shot FILE.png       # save what the page shows now
nyx web shot --changes FILE.png # only what looks different since your last picture; =N: since picture N
nyx web shot REF FILE.png       # only this element
nyx web shot --small FILE.png   # all that is in view, reduced
nyx web shot --marks FILE.png   # with the references written on it; goes with each of these
nyx web click --at X,Y      # click a point of the picture: only for what has no reference
nyx web wait --changed      # wait until something in view looks different and is at rest
```

The `note` of a picture says how a point of it becomes one for `click --at`, as in
`a point X,Y of the picture is 752+X*0.5,539+Y*0.5 for click --at`: do that sum.
`ok  nothing changed since picture 3` writes no file. If you no longer have the picture
of that number, use `shot --small`; `shot --changes=N FILE`, with the last number you
have, gives all that is in view when N is not the last. `note  something keeps moving in …`: a spinner
or the like is there and is not counted; do not look again for it alone. `shot --changes` can write several, all named
in the reply. For something that has no words, such as a chart that loads, use
`wait --changed`, then `shot --changes`.

To act by what you see:

1. `nyx web shot --small --marks /tmp/page.png`, then open the file.
2. Act by the numbers in it: `nyx web click e14`. A tag has the colour of the
   outline it belongs to.
3. Only for what has no number, such as a map or a drawing, use
   `nyx web click --at X,Y`. X and Y are px of the page from the top left of
   what shows; the `note` of `shot` says how to get them. When it says that
   the picture has 2 dots to a px, halve what you measure in it. The reply says
   what was there: `clicked e14 “Save”` or `clicked <canvas> at 300,200`. Take
   a new picture after the page moved.

Keep a picture for the person: `nyx web shot /tmp/page.png`.

To show the person on their phone what you see, run `nyx remote show --title "What it is" FILE.png`,
or `nyx remote show --page --title "What it is"` for this page as it is now. Do that when they ask
to see it or are away, and when it is done, not after each step. It needs no page: any PNG, JPEG,
WebP or GIF will do, and `--text "…"` goes with it or alone. It prints nothing when a phone got it.
