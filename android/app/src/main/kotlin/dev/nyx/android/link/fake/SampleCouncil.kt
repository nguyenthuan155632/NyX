package dev.nyx.android.link.fake

import dev.nyx.android.link.AgreedPoint
import dev.nyx.android.link.ChangedPart
import dev.nyx.android.link.CouncilBudget
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilJoined
import dev.nyx.android.link.CouncilNeed
import dev.nyx.android.link.CouncilObjection
import dev.nyx.android.link.CouncilPlan
import dev.nyx.android.link.CouncilPosition
import dev.nyx.android.link.CouncilRow
import dev.nyx.android.link.CouncilSeat
import dev.nyx.android.link.CouncilTally
import dev.nyx.android.link.CouncilTask
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.CouncilWaits
import dev.nyx.android.link.CouncilWakes
import dev.nyx.android.link.NeedKind
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** Two agents that plan how a phone edits reviews, and do not agree on one point. */
internal object SampleCouncil {
    const val ID = "cn_7k2m9p4x"
    const val OTHER = "cn_4d8w1q6r"
    const val CLAUDE = "Claude Code"
    const val CODEX = "Codex"

    private val seats = listOf(
        CouncilSeat("a", CLAUDE, "present", "t1", "Reads src/reviews.rs"),
        CouncilSeat("b", CODEX, "present"),
    )

    /** As long as a real one, and another for each [of]. */
    fun hash(of: String): String = of.hashCode().toUInt().toString(16).padStart(8, '0').repeat(8)

    fun row(id: String, n: Int, title: String, text: String, sign: String, word: String, settled: Boolean, approved: Boolean = false, turns: Int = 0) =
        hash("$id$n$text").let { CouncilRow(id, "$id@$n#${it.take(6)}", it, title, text, sign, word, settled, approved, turns) }

    private val rows = listOf(
        row("d1", 1, "Who keeps the review?", "The Mac keeps the review, the phone has a copy", "=", "agreed", true, turns = 4),
        row("d2", 2, "Does it work without a link?", "An edit works offline and is sent later", "=!", "agreed, 1 concern", true, turns = 6),
        row("d3", 2, "What is sent between phone and Mac?", "The whole text, with a count for each review", "<>", "disputed", false, turns = 26),
        row("d4", 1, "How long is a draft kept?", "Until the review is closed", "=", "agreed", true, turns = 2),
        row("d5", 1, "Who sees a draft?", "Only the person who writes it", "?", "open", false),
    )

    val decide = CouncilNeed(
        about(NeedKind.DECIDE, "d3"),
        urgent = true,
        question = rows[2].title,
        revision = rows[2].revision,
        agreed = listOf(AgreedPoint("d1", rows[0].text.orEmpty()), AgreedPoint("d2", rows[1].text.orEmpty())),
        positions = listOf(
            CouncilPosition(CLAUDE, "a", "Each keystroke as an operation", null, "Merging takes more than 5 ms", "There is more code than we need", "confirmed"),
            CouncilPosition(CODEX, "b", "The whole text, with a count for each review", "e1", "An edit is lost with it", "Two edits at once ask the person", "confirmed"),
        ),
        ways = listOf("better_evidence", "another_idea", "later", "own_words").map(::JsonPrimitive),
        waits = CouncilWaits(agents = 2, tasks = 3, experiments = 1),
    )

    val discussing = CouncilView(
        ID,
        seq = 88,
        title = "Make the phone edit reviews",
        phase = "talking",
        seats = seats,
        rows = rows,
        of = rows.size,
        needs = listOf(decide),
        tasks = listOf(
            CouncilTask("t1", "Keep a count for each review", "a", "running"),
            CouncilTask("t2", "Edit on the phone", "b", "ready", held = true),
            CouncilTask("t3", "Show two edits at once", null, "open", held = true),
        ),
        plan = CouncilPlan("plan 2 · 7da2", 2, hash("plan 2")),
        tally = CouncilTally(agreed = 2, withConcern = 1, open = 2),
        budget = CouncilBudget(42, 120),
        wakes = CouncilWakes(true, 17, 20),
        talk = 3,
    )

    fun approve(plan: CouncilPlan, changed: List<ChangedPart>, tally: CouncilTally) = CouncilNeed(
        buildJsonObject { putJsonObject(NeedKind.APPROVE) { put("plan", plan.hash) } },
        urgent = true,
        name = plan.name,
        changed = changed,
        objections = listOf(CouncilObjection("d3", CLAUDE, "Two edits at once ask the person too often")),
        commands = listOf("cargo test -p nyx-remote", "./gradlew :app:testDebugUnitTest"),
    ).also { check(tally.open == 0) }

    /** All is settled, after a plan that was approved before. */
    val approval = discussing.run {
        val plan = CouncilPlan("plan 3 · 7be2", 3, hash("plan 3"))
        val tally = CouncilTally(agreed = 3, withConcern = 1, byYou = 1, overAnObjection = 1)
        copy(
            seq = 104,
            phase = "approval",
            rows = rows.map {
                when (it.id) {
                    "d3" -> it.copy(sign = "+", word = "yours, $CLAUDE objects", settled = true)
                    "d5" -> it.copy(sign = "=", word = "agreed", settled = true)
                    else -> it.copy(approved = true)
                }
            },
            needs = listOf(approve(plan, listOf(ChangedPart("d3", "The times of both are compared", rows[2].text), ChangedPart("t3", title = "Show two edits at once")), tally)),
            plan = plan,
            tally = tally,
        )
    }

    /** What was approved is built, and can land. */
    val built = approval.run {
        copy(
            seq = 140,
            phase = "review",
            rows = rows.map { it.copy(approved = true) },
            needs = listOf(CouncilNeed(JsonPrimitive(NeedKind.LAND))),
            tasks = tasks.map { it.copy(state = "joined", held = false) },
            plan = plan.copy(holds = true),
            joined = CouncilJoined(hash("commit"), "main", hash("tip"), true),
            mayLand = true,
        )
    }

    val second = CouncilView(
        OTHER,
        seq = 12,
        title = "Faster start of the app",
        phase = "alone",
        seats = listOf(CouncilSeat("a", CLAUDE, "present"), CouncilSeat("b", CODEX, "present")),
        plan = CouncilPlan("plan 0 · 1c40", 0, hash("plan 0")),
        budget = CouncilBudget(6, 60),
        wakes = CouncilWakes(true, 20, 20),
    )

    fun about(kind: String, on: String) = buildJsonObject { put(kind, on) }

    /** [now] is in milliseconds. */
    fun turns(now: Long): List<CouncilTurn> {
        fun turn(n: Int, from: String, kind: String, text: String, cites: List<String> = emptyList()) =
            CouncilTurn("d3.$n", from, kind = kind, text = text, cites = cites, at = now - (30 - n) * 90_000L, seq = 20L + n)
        val first = listOf(
            turn(1, CLAUDE, "claim", "Send each keystroke as an operation. Nothing is lost when both sides type."),
            turn(2, CODEX, "counter", "Two phones have no clock in common. Send the whole text with a count, and refuse what is behind."),
        )
        val middle = (3..23).map { turn(it, if (it % 2 == 1) CLAUDE else CODEX, "talk", "A smaller question about how edits are put in order, number $it.") }
        val last = listOf(
            turn(24, CODEX, "evidence", "I replayed 200 edits over a slow link: 14 were lost with times, none with a count.", listOf("e1")),
            turn(25, CouncilTurn.PERSON, "talk", "What happens when both of us edit the same line?"),
            turn(26, CLAUDE, "answer", "With a count the second one is asked. That is rare, but I would rather merge it."),
        )
        return first + middle + last
    }

    val evidence = CouncilEvidence(
        "e1",
        "200 edits over a slow link",
        "Times lose edits, a count does not",
        CODEX,
        listOf("d3"),
        "only_told",
        listOf("cargo", "bench", "edits"),
        "edits              200\nlost with times     14\nlost with a count    0",
        cut = true,
        bytes = 1204,
    )
}
