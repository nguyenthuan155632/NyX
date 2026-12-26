//! What `nyx review help` says. Agents read it to learn the format, so it has
//! a whole example and every limit.

pub const HELP: &str = r#"Show the findings of a code review in NyX's Git panel, as you find them

Usage:
  nyx review start [--base REF | --staged | --commit REV | --pr NUMBER]
                   [--title TEXT] [--agent NAME] [--json]
                             begin a review of the repository you are in, and
                             print its id, such as r_1. NAME is shown with
                             each finding. What is reviewed:
                             (nothing)     the working tree against HEAD, with
                                           files git does not track yet
                             --staged      only what is staged, against HEAD
                             --base REF    this branch against where it left
                                           REF, such as main; not what is not
                                           committed. A REF that is no branch or
                                           tag stays the commit it is now
                             --commit REV  that commit against its parent
                             --pr NUMBER   a pull request of this repository's
                                           GitHub, as it is there now. Its
                                           commits have to be fetched already;
                                           gh says which ones they are
  nyx review add REVIEW [--as TOKEN] --json -|FILE
                             publish one finding, read from standard input or
                             FILE. Do so as soon as you have it: the person
                             sees it at once, and nothing they do is
                             interrupted
  nyx review contributor REVIEW --name NAME [--role TEXT] [--json]
                             let another reviewer add to a review of yours,
                             and print the token that is theirs. They give it
                             with --as, in any pane; it is not told again
  nyx review list REVIEW [--json]
                             the findings: FINDING (as the commands below take
                             it), severity, status, whether it was checked,
                             whether its lines are still there, where they
                             are, title. Lines are resolved, stale (they say
                             something else now) or unavailable (they never
                             were there, or cannot be looked up). --json has
                             all of each finding, and which ones are probably
                             the same issue
  nyx review status REVIEW FINDING open|assigned|resolved
                    [--to NAME] [--note TEXT] [--as TOKEN]
                             say how a finding stands, resolved once it is
                             repaired. assigned needs --to, who works on it.
                             Only the person says acknowledged or dismissed,
                             and only they take back what they said: opened
                             again, a finding is what they said before
  nyx review verify REVIEW FINDING --result passed|failed
                    [--note TEXT] [--as TOKEN]
                             say that you checked a finding again, and how in
                             the note. That is apart from its status
  nyx review verify REVIEW FINDING --build BUILD [--as TOKEN]
                             the same of what a run of browser tests found, by
                             its attempts alone: verified when the assertion
                             that failed was tried again on BUILD and holds,
                             and never failed there or on a later build.
                             Refused, with the reason, when they do not say
  nyx review locate REVIEW FINDING PATH:LINE[-LINE] [--cause TEXT]
                    [--as TOKEN]
                             say where in the code a finding of yours may come
                             from, and why. The cause is shown as a guess
  nyx review changes REVIEW FINDING [--as TOKEN] [--json]
                             what was changed since the review began: in the
                             lines of the finding, in their files, elsewhere
  nyx review request REVIEW [FINDING...] [--as TOKEN]
                             print a request to repair these findings, or all
                             that are neither resolved nor dismissed or whose
                             check failed, with the lines they are about and
                             when each is done
  nyx review finish REVIEW   say that nothing more comes. How findings stand
                             can still be said
  nyx review dismiss REVIEW  remove a review of yours, finished or not, with
                             all its findings; the person can do so too
  nyx review export REVIEW [FILE]
                             write the whole review as JSON to FILE, which
                             may not be there yet, or to standard output
  nyx review import FILE|-   show such a review of the repository you are in,
                             as a new one that is yours; all of it or nothing
  nyx review import --from swarm [--to REVIEW] [--title TEXT] FILE|-
                             take what nyx web swarm results RUN --json says: a
                             finding for each assertion that failed, and all
                             attempts for the report. Without --to they go into
                             the open review of yours that has this suite, or
                             into a new one. The same again changes nothing
  nyx review report REVIEW [--baseline FILE] [--json]
                             what came of the scenarios and attempts of such
                             runs, and which repairs were seen to hold. FILE
                             has the results of the same scenarios one after
                             the other, to say how much sooner this run was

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

  id          your own name for it: letters, digits and . _ : - (at most 80),
              no dash first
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
              one hunk. A renamed file goes by either of its names. kind file:
              lines of a file, changed or not. Show opens the first one of kind
              diff; the person steps through the others. Lines have to be UTF-8

  reproduce, expected, actual, locations and suggestion may be left out. Any
  other field is an error. A finding has at most 32 KB (32768 bytes), a review
  500 findings, 8 MB of them with their lines, and 16 contributors, and a file
  to import 16 MB. A name has at most 60 bytes and no dash first, a role 200, a
  note 500. NyX keeps the last 20 reviews until it quits, in memory only, and
  sends nothing to GitHub, also of a review of a pull request. It keeps what
  you send and the text of the lines a finding is about, at most 2 KB for each
  location, and nothing else of the terminal, of web pages, or of files outside
  of the repository.

  Each reviewer has its own ids and sequences: the same id by two of them is
  two findings. FINDING is the id of one of yours (those of who started the
  review, or with --as those of that contributor), or NAME/ID of the
  contributor NAME. A contributor says something of its own findings only, who
  started the review of all of them.

  A location that is not there does not stop a finding: it is published without
  that place, and a warning on standard error says why. Mend it by sending the
  finding again with a higher sequence.

Exit status:
  0  done
  1  Git or a file could not be read or written, or gh could not say what a
     pull request is
  2  the command or the JSON is not valid; nothing was sent
  3  not in a pane of a running NyX, or it did not answer in time; it does not
     act on the command later either, so it can be run again
  4  NyX refused, and nothing changed: no such review or finding, a pane that
     is gone, a review of another pane, a finished one, a token it does not
     know, a finding of somebody else, a status that is the person's, a
     sequence out of order, too much of something, or attempts that do not
     say whether a finding is gone
"#;
