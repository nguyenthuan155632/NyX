package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.PictureRef.Source

/** A conversation of a whole day, to scroll through. It is the same each time, so that it can be measured with. */
object SampleLong {
    private const val ROUNDS = 40
    private const val PAUSE = 1_800L

    fun day(now: Long): List<AgentItem> = (0 until ROUNDS).flatMap { round(it, now - (ROUNDS - it) * PAUSE) }

    /** What comes next while it is read: a message that grows by a few words at a time. */
    fun growing(words: Int): Message =
        Message("long growing", ANSWERS[1].split(' ').let { all -> List(words) { all[it % all.size] } }.joinToString(" "))

    private fun round(n: Int, at: Long): List<AgentItem> = buildList {
        add(Prompt("d$n p", PROMPTS[n % PROMPTS.size], at = at))
        repeat(1 + n % 4) { step ->
            val kind = Step.Kind.entries[(n + step) % Step.Kind.entries.size]
            val pictures = if (n % 6 == 2 && step == 0) shots("d$n s$step", 1 + n % 4) else emptyList()
            add(Step("d$n s$step", kind, TITLES.getValue(kind), note = "src/auth", failed = (n + step) % 7 == 3, pictures = pictures, at = at + 60))
        }
        add(Message("d$n m", ANSWERS[n % ANSWERS.size], at = at + 300))
    }

    private fun shots(item: String, count: Int) = List(count) {
        if (it % 2 == 0) PictureRef("$item:$it", "Page $it", Source.Screenshot, 1600, 1000)
        else PictureRef("$item:$it", "Phone $it", Source.Screenshot, 1080, 2160)
    }

    private val TITLES = mapOf(
        Step.Kind.Read to "Read 3 files",
        Step.Kind.Edit to "Edited timeout.ts",
        Step.Kind.Run to "Ran pnpm test auth",
        Step.Kind.Search to "Searched for issuedAt",
        Step.Kind.Other to "Used screenshot",
    )

    private val PROMPTS = listOf(
        "The login keeps timing out before the token refreshes. Find out why and fix it.",
        "Now do the same for the refresh that runs in the background, and add a test for the case where both of them " +
            "expire within the same second. Leave the public interface as it is, other teams use it.",
        "Yes, go on",
        "How does it look on a phone?",
    )

    private const val CODE = """```kotlin
/** Asks for a new token shortly before the old one ends. */
class Refresher(private val clock: Clock, private val api: TokenApi) {
    private var timer: Job? = null

    fun start(scope: CoroutineScope, token: Token) {
        timer?.cancel()
        timer = scope.launch {
            val left = token.issuedAt + token.lifetime - clock.now()
            delay((left - EARLY).coerceAtLeast(0))
            // Never twice at the same time.
            val next = runCatching { api.refresh(token) }
            next.onSuccess { start(scope, it) }.onFailure { error -> Log.w("Session", "The token could not be refreshed, asking the person", error) }
        }
    }

    private companion object {
        const val EARLY = 30_000L
    }
}
```"""

    private val ANSWERS = listOf(
        "The timer starts from when the page loads, **not** from when the token was issued. I’ll move it to `issuedAt` " +
            "and add a test.\n\n$CODE\n\nThe old call in `session.ts` is gone. It held a second timer that nobody stopped.",
        "It holds now. What changed:\n\n- the timer starts at `issuedAt`, **not** at page load\n- `session.ts` asks for a " +
            "new token *once*, then gives up\n- a page that was open for long asks in time, also when the phone slept in " +
            "between and its clock went on without it\n  - once, with the old one\n  - never twice at the same time\n\n" +
            "The clock of the server counts. A phone that is five minutes late still refreshes in time, as the time that " +
            "is left is worked out from what the server said, and the difference between both clocks is kept with the token.",
        SampleAnswers.ALL_OF_MARKDOWN,
        "Two of the three places are done.\n\n## What is left\n\n1. The background refresh has its own copy of the timer\n" +
            "2. The admin page signs out instead of asking\n\n```ts\nexport function left(token: Token, now = Date.now()) {\n" +
            "  return Math.max(0, token.issuedAt + token.ttl - now - EARLY)\n}\n```\n\n> Shall I take the background one first? " +
            "It is the one that is used most.",
        "Done.",
    )
}
