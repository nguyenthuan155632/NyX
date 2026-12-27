package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.PictureRef.Source

/** Longer conversations than those of the designs: one with all of Markdown, one with pictures. */
object SampleAnswers {
    fun long(): List<AgentItem> = listOf(
        Prompt("l1", "How does the refresh work now? Write it down for the others."),
        Step("l2", Step.Kind.Read, "Read 3 files", note = "src/auth"),
        Step("l3", Step.Kind.Search, "Searched for issuedAt"),
        Message("l4", ALL_OF_MARKDOWN),
    )

    fun pictures(): List<AgentItem> = listOf(
        Prompt(
            "v1",
            "The sign-in page looks broken on my phone. It should look like the page on the web.",
            listOf(phone("v1:0", "signin-phone.png", Source.Prompt)),
        ),
        Step("v2", Step.Kind.Read, "Read signin.css"),
        Step("v3", Step.Kind.Read, "Read home.png", pictures = listOf(web("v3:0", "home.png", Source.Read))),
        Message("v4", "The form has a fixed width of 480 px, wider than the phone. I’ll let it shrink."),
        Step("v5", Step.Kind.Edit, "Edited signin.css", added = 6, removed = 2),
        Step("v6", Step.Kind.Run, "Ran pnpm build", result = "exit 0"),
        Step(
            "v7",
            Step.Kind.Other,
            "Used screenshot",
            pictures = listOf(
                phone("v7:0", "Sign in, small phone", Source.Screenshot),
                phone("v7:1", "Sign in, large phone", Source.Screenshot),
                web("v7:2", "Sign in, laptop", Source.Screenshot),
                web("v7:3", "Home, laptop", Source.Screenshot),
                phone("v7:4", "Home, phone", Source.Screenshot),
            ),
        ),
        Message("v8", "It fits now, on a small phone too. The laptop looks as before."),
    )

    private fun phone(id: String, title: String, source: Source) = PictureRef(id, title, source, 1080, 2160)

    private fun web(id: String, title: String, source: Source) = PictureRef(id, title, source, 1600, 1000)

    const val ALL_OF_MARKDOWN = """# Refreshing a session

A token lives for **15 minutes**. The timer starts at `issuedAt`, *not* when the page loads, so a page that was open for long asks in time.

## What happens

1. `startRefresh` works out how much time is left
2. Shortly before the end it asks for a new token
   - once, with the old one
   - never twice at the same time
3. If that fails, the person signs in again

```ts
export function startRefresh(token: Token) {
  const age = Date.now() - token.issuedAt // how old it is
  const left = token.ttl - age - EARLY
  timer = setTimeout(refresh, Math.max(0, left))
}
```

### Where it matters

| Page | Before | Now | Checked with |
|:-----|-------:|----:|--------------|
| Sign in | 401 after 15 min | stays | `session.test.ts` |
| Orders | 401 | stays | `orders.test.ts` |
| Admin | signs out | asks once | by hand |

> The clock of the server counts. A phone that is **five minutes late** still refreshes in time.

---

More is in [the guide to sessions](https://example.com/sessions)."""

    /** Prompts that came through Pilot, and the signs of a terminal between the words. */
    fun pointed(): List<AgentItem> = listOf(
        Prompt(
            "o1",
            "hello\n\nTarget A · terminal · ⏺ Hello! What do you want to work on?\n> ⏺ Hello! What do you want to work on?\n" +
                "To highlight A while explaining, run nyx pilot point p_4k9v0c2m7x1qhd3t \"short label\"",
        ),
        Message("o2", "⏺ Hello again. ⏸ and ⏹ are signs of a terminal, ✔ and ⚠ too, and 😀 is a picture.\n\n```\n⏺ Ran 13 tests\n```"),
        Prompt(
            "o3",
            "Does this come from that? 😀\n\nTarget A · terminal · 1 failed, 12 passed\n> 1 failed, 12 passed\n>   ⏵ session is refreshed\n" +
                "To highlight A while explaining, run nyx pilot point p_4k9v0c2m7x1qhd3t \"short label\"\n\n" +
                "Target B · editor · src/auth/session.ts:41-42 · unsaved\n>   const now = Date.now()\n>   return session.expires <= now\n" +
                "To highlight B while explaining, run nyx pilot point p_8w3n5r0z6bjf2csy \"short label\"",
        ),
        Message("o4", "Yes. The test reads the clock before the session is made."),
    )
}
