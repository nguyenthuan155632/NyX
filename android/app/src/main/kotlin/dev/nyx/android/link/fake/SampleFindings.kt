package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Severity
import dev.nyx.android.link.Finding.Status
import dev.nyx.android.link.FindingLines
import dev.nyx.android.link.Hunk
import dev.nyx.android.link.Review

/** The content of the designs of the review findings. Times are in Unix seconds. */
object SampleFindings {
    const val TWICE = "f_twice"
    const val DELAY = "f_delay"
    const val IMPORT = "f_import"
    const val CARD = "f_card"
    const val DISCOUNT = "f_discount"

    private const val MINUTE = 60L
    private const val DAY = 24 * 60 * MINUTE

    val agents = listOf(
        AgentTarget(11, "claude", "In api-server, knows this change"),
        AgentTarget(21, "codex", "In web, free now"),
        AgentTarget(null, "New agent", "Opens a tab in ~/code/api-server"),
    )

    private val twice = Finding(
        TWICE,
        "codex",
        Severity.High,
        "Refresh can fire twice if the tab wakes up",
        "If the laptop sleeps past the delay, both the old timer and the wake handler call refresh. " +
            "The second call signs the person out.",
        "src/auth/timeout.ts",
        29,
        32,
    )

    fun repaired(finding: Finding, by: String, now: Long): Finding = finding.copy(
        end = if (finding.id == TWICE) 33 else finding.end,
        status = Status.Resolved,
        assignee = null,
        repair = Finding.Repair(by, now, if (finding.id == TWICE) TWICE_REPAIR else null),
    )

    private const val TWICE_REPAIR = "The old timer is cleared before a new one starts."

    fun reviews(now: Long): List<Review> = listOf(
        Review(
            id = "r_1",
            title = "Review of fix/login-timeout",
            subject = "fix/login-timeout",
            repo = SampleChanges.API,
            reviewers = listOf("codex"),
            at = now - 12 * MINUTE,
            filesRead = 5,
            files = 5,
            findings = listOf(
                twice,
                Finding(
                    DELAY,
                    "codex",
                    Severity.Medium,
                    "Negative delay hides a clock problem",
                    "When the clock of the phone is ahead, the delay is below zero and is quietly made 0. " +
                        "The token is then refreshed on every page.",
                    "src/auth/timeout.ts",
                    32,
                    32,
                ),
                Finding(
                    IMPORT,
                    "codex",
                    Severity.Low,
                    "Unused import",
                    "Nothing in this file calls warn.",
                    "src/auth/session.ts",
                    4,
                    4,
                    status = Status.Resolved,
                    repair = Finding.Repair("claude", now - 8 * MINUTE, "The import is gone."),
                    check = Finding.Check(passed = true, by = "codex"),
                ),
            ),
        ),
        Review(
            id = "r_2",
            title = "Review of feat/new-checkout",
            subject = "feat/new-checkout",
            repo = SampleChanges.WEB,
            reviewers = listOf("claude"),
            at = now - DAY,
            findings = listOf(
                Finding(
                    CARD,
                    "claude",
                    Severity.High,
                    "Card form posts before validation",
                    "The submit handler sends the request, then checks the card number.",
                    "src/pay/form.tsx",
                    61,
                    70,
                    stale = true,
                ),
                Finding(
                    DISCOUNT,
                    "claude",
                    Severity.Medium,
                    "Total ignores the discount",
                    "The sum is taken from the prices of the items. A discount of the cart is never taken off.",
                    "src/pay/total.ts",
                    18,
                    18,
                ),
            ),
        ),
    )

    /** The first review of [reviews] with its first finding repaired three minutes ago. */
    fun repaired(now: Long): List<Review> = reviews(now).map { review ->
        review.copy(
            findings = review.findings.map { if (it.id == TWICE) repaired(it, "claude", now - 3 * MINUTE) else it },
        )
    }

    fun running(now: Long): List<Review> =
        listOf(reviews(now).first().copy(state = Review.State.Running, at = now, filesRead = 2, findings = emptyList()))

    fun stopped(now: Long): List<Review> =
        listOf(reviews(now).first().copy(state = Review.State.Stopped, filesRead = 2, findings = listOf(twice)))

    fun lines(finding: Finding): FindingLines? = when (finding.id) {
        TWICE -> if (finding.status == Status.Resolved) twiceRepaired else twiceLines
        DELAY -> twiceLines
        IMPORT -> cut(SampleChanges.diff(finding.path), 1, 5)
        CARD -> if (finding.stale) cardThen else linesNow(finding)
        DISCOUNT -> cut(SampleChanges.diff(finding.path), 16, 19)
        else -> null
    }

    fun linesNow(finding: Finding): FindingLines? =
        if (finding.id == CARD) cut(SampleChanges.diff(finding.path), 60, 63) else lines(finding)

    fun repairDiff(finding: Finding): FileDiff? = twiceRepairDiff.takeIf { finding.id == TWICE }

    /** The first hunk of [diff], from line [from] to line [to]. */
    private fun cut(diff: FileDiff?, from: Int, to: Int): FindingLines? {
        val hunk = diff?.hunks?.firstOrNull() ?: return null
        return FindingLines(hunk.copy(lines = hunk.lines.filter { it.new != null && it.new in from..to }))
    }

    private fun lines(diff: String, stale: Boolean = false) = FindingLines(hunksOf(diff).single(), stale)

    private val twiceLines = lines(
        """
        @@ -28 +28,5 @@ startRefresh
         export function startRefresh(token) {
        +  // count from when the token was issued
        +  const age = clock.now() - token.issuedAt
        +  const left = token.lifetime - age - SAFETY_MARGIN
        +  setTimeout(refresh, Math.max(left, 0))
        """,
    )

    private val twiceRepaired = lines(
        """
        @@ -28 +28,5 @@ startRefresh
         export function startRefresh(token) {
        +  clearTimeout(timer)
        +  const age = clock.now() - token.issuedAt
        +  const left = token.lifetime - age
        +  timer = setTimeout(refresh, left)
        """,
    )

    private val twiceRepairDiff = FileDiff(
        "src/auth/timeout.ts",
        hunksOf(
            """
            @@ -28,6 +28,6 @@ startRefresh
             export function startRefresh(token) {
            -  // count from when the token was issued
            +  clearTimeout(timer)
               const age = clock.now() - token.issuedAt
            -  const left = token.lifetime - age - SAFETY_MARGIN
            -  setTimeout(refresh, Math.max(left, 0))
            +  const left = token.lifetime - age
            +  timer = setTimeout(refresh, left)
             }
            """,
        ),
    )

    private val cardThen = lines(
        """
        @@ -60,2 +60,4 @@ submit
         function submit(form) {
        +  post('/orders', form.data())
        +  if (!valid(form.card)) return showError(form)
         }
        """,
        stale = true,
    )
}
