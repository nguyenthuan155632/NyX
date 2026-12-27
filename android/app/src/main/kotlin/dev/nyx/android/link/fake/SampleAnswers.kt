package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.PictureRef.Source

/** Longer conversations than those of the designs: one with all of Markdown, one with pictures. */
object SampleAnswers {
    private const val DAY = 86_400L

    fun long(now: Long): List<AgentItem> = listOf(
        Prompt("l1", "How does the refresh work now? Write it down for the others.", at = now - 120),
        Step("l2", Step.Kind.Read, "Read 3 files", note = "src/auth", at = now - 100),
        Step("l3", Step.Kind.Search, "Searched for issuedAt", at = now - 90),
        Message("l4", ALL_OF_MARKDOWN, at = now - 60),
    )

    fun pictures(now: Long): List<AgentItem> = listOf(
        Prompt(
            "v1",
            "The sign-in page looks broken on my phone. It should look like the page on the web.",
            listOf(phone("v1:0", "signin-phone.png", Source.Prompt)),
            at = now - DAY,
        ),
        Step("v2", Step.Kind.Read, "Read signin.css", at = now - DAY),
        Step("v3", Step.Kind.Read, "Read home.png", pictures = listOf(web("v3:0", "home.png", Source.Read)), at = now - DAY),
        Message("v4", "The form has a fixed width of 480 px, wider than the phone. I’ll let it shrink.", at = now - DAY),
        Step("v5", Step.Kind.Edit, "Edited signin.css", added = 6, removed = 2, at = now - 200),
        Step("v6", Step.Kind.Run, "Ran pnpm build", result = "exit 0", at = now - 180),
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
            at = now - 160,
        ),
        Message("v8", "It fits now, on a small phone too. The laptop looks as before.", at = now - 120),
    )

    private fun phone(id: String, title: String, source: Source) = PictureRef(id, title, source, 1080, 2160)

    private fun web(id: String, title: String, source: Source) = PictureRef(id, title, source, 1600, 1000)

    private const val ALL_OF_MARKDOWN = """# Refreshing a session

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
}
