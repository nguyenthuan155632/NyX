//! What `nyx review help` says. Agents read it to learn the format, so it has
//! a whole example and every limit.

pub const HELP: &str = r#"Show the findings of a code review in NyX's Git panel, as you find them

Usage:
  nyx review start [--base REF] [--title TEXT] [--agent NAME] [--json]
                             begin a review of the repository you are in, and
                             print its id, such as r_1. With --base: HEAD
                             against where it left REF, such as main, without
                             what is not committed. Else: the working tree
                             against HEAD, with files git does not track yet.
                             NAME is shown with each finding
  nyx review add REVIEW --json -|FILE
                             publish one finding, read from standard input or
                             FILE. Do so as soon as you have it: the person
                             sees it at once, and nothing they do is
                             interrupted
  nyx review list REVIEW [--json]
                             the findings, and whether each one's lines are
                             still there: resolved, stale (they say something
                             else now) or unavailable (they never were there)
  nyx review finish REVIEW   say that nothing more comes
  nyx review export REVIEW [FILE]
                             write the whole review as JSON to FILE, which
                             may not be there yet, or to standard output
  nyx review import FILE|-   show such a review of the repository you are in,
                             as a new one that is yours

A finding:
  {
    "version": 1,
    "id": "checkout-duplicate-submit",
    "sequence": 1,
    "severity": "high",
    "category": "correctness",
    "confidence": "reproduced",
    "title": "A second click submits the same order twice",
    "impact": "One checkout creates two orders.",
    "evidence": "The fixture recorded two POST requests before the first reply.",
    "reproduce": ["Delay the first response", "Click Place order twice"],
    "expected": "One order",
    "actual": "Two orders",
    "locations": [
      {"kind":"diff","path":"src/checkout.ts","side":"new","start":41,"end":45},
      {"kind":"file","path":"src/order.ts","start":18,"end":21}
    ],
    "suggestion": "Prevent a second submission while the first is pending."
  }

  id          your own name for it: letters, digits and . _ : - (at most 80)
  sequence    to change a finding, send it again with the same id and a higher
              number. The same again does nothing; a lower one is refused
  severity    critical, high, medium or low: how bad it is when it happens
  category    correctness, performance, reliability, maintainability or
              improvement
  confidence  reproduced, likely or possible: how sure you are, whatever the
              severity
  title       one line, at most 200 bytes
  evidence    what you saw that shows it, at most 16 KB; impact, expected,
              actual and suggestion at most 4 KB each
  reproduce   at most 20 steps of 500 bytes
  locations   at most 10. Paths start at the top folder of the repository.
              kind diff: lines of one side of the review's diff, new for added
              and unchanged lines, old for removed ones; all of them within
              one hunk. kind file: lines of a file, changed or not. Show opens
              the first one of kind diff

  reproduce, expected, actual, locations and suggestion may be left out. Any
  other field is an error. A finding has at most 32 KB (32768 bytes), a review
  500 findings, and a file to import 16 MB. NyX keeps the last 20 reviews until
  it quits, in memory only, and sends nothing to GitHub.

  A location that is not there does not stop a finding: it is published without
  that place, and a warning on standard error says why. Mend it by sending the
  finding again with a higher sequence.

Exit status:
  0  done
  1  Git or a file could not be read or written
  2  the command or the JSON is not valid; nothing was sent
  3  not in a pane of a running NyX, or it did not answer
  4  NyX refused: no such review, one of another pane, a finished one, or a
     sequence out of order
"#;
