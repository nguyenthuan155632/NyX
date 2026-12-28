# Several steps in one call, and saved workflows

Read [SKILL.md](SKILL.md) first: the rules there hold here too.

```sh
nyx web batch 'STEP' 'STEP'...  # several of these in one call
nyx web flow list               # the saved workflows, and what each needs
nyx web flow run NAME KEY=VALUE...  # run one
nyx web flow save NAME --done-text TEXT  # keep the steps you just did
```

## Several steps in one call

`nyx web batch` takes up to 20 steps, each one argument in single quotes with the
words it has after `nyx web`, or one a line on standard input:

```sh
nyx web batch <<'STEPS'
type e2 "It's Hà Nội"
type e3 "2 May"
click e6 --until-text "results" --find "results"
STEPS
```

- Only steps whose references you have already. After a step that leads to
  another page the old ones are gone, so such a step comes last.
- The first word is the result of the whole batch, and means what it always
  does. The `step` lines say what was done and what was `not run`.
- `error  step 2: …; nothing was run`: fix that step and send all of them again.
  Any other result: the steps before it were done. Do not send those again.
- `needs-permission p2`: tell the person, then send the rest behind the wait:
  `nyx web batch 'wait p2 --timeout 120' 'click e7 --read'`. The rest never runs
  by itself. Go by the `note`: a step that met an older prompt was not done and is
  in it again.
- `--timeout` after `batch` is for all steps together.
- `--accept-dialog` goes in the step it is for, and holds for that one:
  `'click e5 --accept-dialog "Sure?"'`. See [chrome.md](chrome.md).

## Workflows: what worked once, in one call

Before a task on a site that may have been done before, look at `nyx web flow list`.
`flow show NAME` tells the steps. Run it when it does what is asked:

```sh
nyx web flow run search city="Hà Nội" --find "results"
nyx web flow run login - <<'VALUES'
email=anna@example.com
password=…
VALUES
```

- What stands on a command line stays in the shell's history: give secrets on
  standard input, with `-` in place of the values.
- `error  missing city; nothing was run`: add it and run again.
- `ok` means that every step was done and the end is as it was saved. `note  … is on
  already, so it was not pressed`: a box that was ticked stays ticked.
- In Chrome it runs through without a question. Before a flow that buys, sends or
  deletes, ask the person as you would before the step itself.
- A step saved with `--accept-dialog` answers OK in each run. `flow list` says so:
  look at `flow show NAME`, and run it only if the person told you to do that action.

Save one after a task with several steps that will come again: a login, a search, a
report. Do the task, check that it worked, then
`nyx web flow save NAME --done-text "Thank you"`. It takes the steps since your last
`open`; `--last N` takes only the last N. Take a text that is there only when it
worked, and that is there each time. Do not save a task for one thing only: the
row you clicked is part of the flow. Read the `note` lines of the reply: a step
that cannot be told from its equals will stop each run.
`error  … shows something typed there before …, so nothing was saved`: the name or
row of that step, or what it waits for, has what you typed in another form. Type it as the page
shows it, or leave that step out. Is it a secret, leave the step out.

When a run stops, nothing goes on by itself. The first word means what it always
does, and the last `note` has the command to go on:

- `needs-permission p2`: tell the person, then run what the note says as it stands,
  also its `--from`, with the values it names: `nyx web flow run login - --wait p2 --from 4`.
- `error  nothing was done: …`: the page is not as it was. The `nearest` lines name
  what comes close, with references you can use. If one of them is clearly the
  same thing, do that step by hand, then `--from` the next one. Then
  `nyx web flow save NAME --replace` keeps it as it is now. If you are not sure,
  read the page, or ask.
- `goes to … now, and went to …`: the form or link leads to another site. Do not do
  it by hand: tell the person.
- `timed-out`, `loading` or another `error`: read first whether the step was done. Never
  repeat one that sends a form before you know.
- `paused`: `nyx web wait`, then read, then `--from`.
- `denied`: the same as ever. Do not go on another way.
