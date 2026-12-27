package dev.nyx.android.findings

import dev.nyx.android.diff.DiffRow
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Severity
import dev.nyx.android.link.Finding.Status
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Review
import dev.nyx.android.link.fake.SampleFindings
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FindingWordsTest {
    private val words = phoneWords()
    private val reviews = SampleFindings.reviews(NOW)
    private val finding = reviews.first().findings.first()

    private fun finding(id: String, severity: Severity) = finding.copy(id = id, severity = severity)

    @Test
    fun `the worst comes first and the order stays among equals`() {
        val review = reviews.first().copy(
            findings = listOf(
                finding("a", Severity.Low),
                finding("b", Severity.High),
                finding("c", Severity.Critical),
                finding("d", Severity.High),
            ),
        )
        assertEquals(listOf("c", "b", "d", "a"), review.sorted().map { it.id })
    }

    @Test
    fun `what became of it goes before whether its lines are there`() {
        assertEquals(Standing.Open, finding.standing)
        assertEquals(Standing.Stale, finding.copy(stale = true).standing)
        assertEquals(Standing.Stale, finding.copy(stale = true, status = Status.Acknowledged).standing)
        assertEquals(Standing.Dismissed, finding.copy(stale = true, status = Status.Dismissed).standing)
        assertEquals(Standing.Repaired, finding.copy(stale = true, status = Status.Resolved).standing)
        val failed = finding.copy(status = Status.Resolved, check = Finding.Check(false, "codex"))
        assertEquals(Standing.Failed, failed.standing)
        assertTrue(failed.isLeft)
    }

    @Test
    fun `what is left is counted as on the Mac`() {
        assertEquals(4, findingsLeft(reviews))
        assertEquals(3, findingsLeft(SampleFindings.repaired(NOW)))
        assertEquals(0, findingsLeft(emptyList()))
    }

    @Test
    fun `filters have counts, and only those that have some`() {
        assertEquals(listOf("All 5", "Open 3", "Repaired 1", "Stale 1"), filters(reviews, words).map { it.second })
        val dismissed = listOf(reviews.first().copy(findings = listOf(finding.copy(status = Status.Dismissed))))
        assertEquals(listOf("All 1", "Open 0", "Dismissed 1"), filters(dismissed, words).map { it.second })
    }

    @Test
    fun `a filter leaves out the reviews without a match`() {
        assertEquals(listOf("r_2"), filtered(reviews, Standing.Stale).map { it.id })
        assertEquals(5, filtered(reviews, null).sumOf { it.findings.size })
    }

    @Test
    fun `places in words`() {
        assertEquals("src/auth/timeout.ts:29-32", finding.place)
        assertEquals("src/auth/, lines 29 to 32", finding.placeInWords(words))
        assertEquals("line 4", finding.copy(path = "a.ts", start = 4, end = 4).placeInWords(words))
        assertEquals("a.ts:4", finding.copy(path = "a.ts", start = 4, end = 4).place)
    }

    @Test
    fun `reviews in words`() {
        assertEquals("By codex, 12 minutes ago", reviewNote(reviews[0], NOW, words))
        assertEquals("By claude, yesterday", reviewNote(reviews[1], NOW, words))
        val two = reviews[0].copy(reviewers = listOf("codex", "claude"), state = Review.State.Running)
        assertEquals("By codex and claude, still reviewing", reviewNote(two, NOW, words))
        assertEquals(
            "codex read 2 of 5 files. Nothing it found so far is lost.",
            stoppedNote(SampleFindings.stopped(NOW).first(), words),
        )
        assertEquals("codex and claude are reviewing", reviewing(two, words))
        assertEquals("an agent is reviewing", reviewing(two.copy(reviewers = emptyList()), words))
        assertEquals("a, b and c", names(listOf("a", "b", "c"), words))
        assertEquals("1 file read", progress(reviews[0].copy(filesRead = 1, files = null), words))
    }

    @Test
    fun `how long ago`() {
        assertEquals("just now", ago(NOW + 5, NOW, words))
        assertEquals("1 minute ago", ago(NOW - 60, NOW, words))
        assertEquals("2 hours ago", ago(NOW - 2 * 3600 - 59, NOW, words))
        assertEquals("3 days ago", ago(NOW - 3 * 86_400, NOW, words))
    }

    @Test
    fun `what can be done depends on where it stands`() {
        assertEquals(
            listOf(FindingAction.AskRepair, FindingAction.Acknowledge, FindingAction.Dismiss),
            actionsOf(finding),
        )
        val repaired = finding.copy(status = Status.Resolved)
        assertEquals(FindingAction.SeeRepair, actionsOf(repaired, repair = true).first())
        assertEquals("no button that leads nowhere", listOf(FindingAction.Reopen), actionsOf(repaired))
        assertEquals(listOf(FindingAction.Reopen), actionsOf(finding.copy(status = Status.Dismissed)))
        assertTrue(FindingAction.SeeNow in actionsOf(finding.copy(stale = true)))
        assertTrue(FindingAction.SeeThen in actionsOf(finding.copy(stale = true), now = true))
    }

    @Test
    fun `the finding is there with its lines, before them and without them`() {
        val lines = SampleFindings.lines(finding)!!
        val rows = findingRows(finding, Loaded.Ready(lines), words)
        assertEquals(DiffRow.Inset(finding.id), rows.last())
        assertEquals(4, rows.count { it is DiffRow.Line && it.marked })
        assertEquals(DiffRow.Inset(finding.id), findingRows(finding, Loaded.Loading, words).last())
        assertEquals(DiffRow.Notice("Gone."), findingRows(finding, Loaded.Failed("Gone."), words).first())

        val stale = reviews[1].findings.first()
        val then = findingRows(stale, Loaded.Ready(SampleFindings.lines(stale)!!), words)
        assertEquals(DiffRow.Head("Line 60, submit, at review time"), then.first())
    }
}
