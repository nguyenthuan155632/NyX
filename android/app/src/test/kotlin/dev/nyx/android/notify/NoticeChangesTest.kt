package dev.nyx.android.notify

import dev.nyx.android.link.Ask
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleAsks
import dev.nyx.android.notify.NoticeChange.Clear
import dev.nyx.android.notify.NoticeChange.Raise
import dev.nyx.android.settings.NotificationChoices
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val NOW = 1_800_000_000L

class NoticeChangesTest {
    private val all = NotificationChoices(longCommand = true)

    private fun agent(state: State, question: String? = null, detail: String? = null, since: Long = NOW, id: Long = 11) =
        Pane(id, "claude", Kind.Agent, state, detail, since, question)

    private fun command(state: State, since: Long?, kind: Kind = Kind.Command) =
        Pane(12, "tests", kind, state, "all passed", since)

    private fun at(vararg panes: Pane, asks: Map<Long, Ask> = emptyMap()) = Snapshot(
        Workspace(
            listOf(Window(1, 1, listOf(Tab(2, "api-server", null, null, Layout.Leaf(11), panes.toList())))),
        ),
        asks,
    )

    private fun changes(
        before: Snapshot?,
        after: Snapshot,
        choices: NotificationChoices = all,
        openPane: Long? = null,
    ) = noticeChanges(before, after, choices, openPane)

    private val working = at(agent(State.Working))
    private val waiting = at(agent(State.Waiting, "Run it?"))

    @Test
    fun `an agent that begins to wait is told with its question and place`() {
        val change = changes(working, waiting).single() as Raise
        assertTrue(change.alert)
        assertEquals(Notice(1, 2, 11, "api-server", "claude", Says.Asks("Run it?"), NOW), change.notice)
    }

    @Test
    fun `nothing changes while nothing changes`() {
        assertEquals(emptyList<NoticeChange>(), changes(waiting, waiting))
        assertEquals(emptyList<NoticeChange>(), changes(working, at(agent(State.Working, detail = "still"))))
    }

    @Test
    fun `the first snapshot tells who waits, not what had finished`() {
        val first = at(agent(State.Waiting, "Run it?"), agent(State.Finished, id = 12))
        assertEquals(listOf(11L), changes(null, first).map { it.pane })
        assertEquals(emptyList<NoticeChange>(), changes(null, Snapshot(null)))
    }

    @Test
    fun `details of the same question are filled in quietly`() {
        val detailed = at(agent(State.Waiting, SampleAsks.Push.question), asks = mapOf(11L to SampleAsks.Push))
        val plain = at(agent(State.Waiting, SampleAsks.Push.question))
        val change = changes(plain, detailed).single() as Raise
        assertEquals(false, change.alert)
        assertEquals(SampleAsks.Push, (change.notice.says as Says.Asks).ask)
    }

    @Test
    fun `a question that becomes known later is no second alarm`() {
        assertEquals(false, (changes(at(agent(State.Waiting)), waiting).single() as Raise).alert)
    }

    @Test
    fun `another question is news, also in the same words`() {
        assertTrue((changes(waiting, at(agent(State.Waiting, "And this?"))).single() as Raise).alert)
        assertTrue((changes(waiting, at(agent(State.Waiting, "Run it?", since = NOW + 5))).single() as Raise).alert)
    }

    @Test
    fun `details of another question are not mixed in`() {
        val stale = at(agent(State.Waiting, "Delete it?"), asks = mapOf(11L to SampleAsks.Migration))
        assertEquals(Says.Asks("Delete it?", null), (changes(working, stale).single() as Raise).notice.says)
    }

    @Test
    fun `the notice goes when the agent stops waiting`() {
        assertEquals(listOf(Clear(11)), changes(waiting, working))
        assertEquals(listOf(Clear(11)), changes(waiting, at(agent(State.Idle))))
        assertEquals(listOf(Clear(11)), changes(waiting, at()))
        assertEquals(listOf(Clear(11)), changes(waiting, Snapshot(null)))
    }

    @Test
    fun `a finished agent is told, in place of its question if it had one`() {
        val finished = at(agent(State.Finished, detail = "6 files changed"))
        for (before in listOf(working, waiting)) {
            val change = changes(before, finished).single() as Raise
            assertEquals(Says.Finished("6 files changed"), change.notice.says)
        }
    }

    @Test
    fun `an agent that stopped with an error is told as that`() {
        val change = changes(working, at(agent(State.Failed, detail = "The build failed"))).single() as Raise
        assertEquals(Says.StoppedWithError("The build failed"), change.notice.says)
    }

    @Test
    fun `finished work is forgotten when new work begins, but not when the pane falls idle`() {
        val finished = at(agent(State.Finished))
        assertEquals(listOf(Clear(11)), changes(finished, working))
        assertEquals(emptyList<NoticeChange>(), changes(finished, at(agent(State.Idle))))
    }

    @Test
    fun `every choice can be turned off`() {
        assertEquals(emptyList<Raise>(), changes(working, waiting, all.copy(needsAnswer = false)).filterIsInstance<Raise>())
        val finished = at(agent(State.Finished))
        assertEquals(emptyList<Raise>(), changes(working, finished, all.copy(finishes = false)).filterIsInstance<Raise>())
        val failed = at(agent(State.Failed))
        assertEquals(emptyList<Raise>(), changes(working, failed, all.copy(stopsWithError = false)).filterIsInstance<Raise>())
        val long = at(command(State.Running, NOW)) to at(command(State.Finished, NOW + 600))
        assertEquals(
            emptyList<Raise>(),
            changes(long.first, long.second, all.copy(longCommand = false)).filterIsInstance<Raise>(),
        )
    }

    @Test
    fun `an answered question goes even when finished work is not told`() {
        assertEquals(listOf(Clear(11)), changes(waiting, at(agent(State.Finished)), all.copy(finishes = false)))
    }

    @Test
    fun `the open pane says nothing, and its old question goes`() {
        assertEquals(emptyList<Raise>(), changes(working, waiting, openPane = 11).filterIsInstance<Raise>())
        assertEquals(emptyList<Raise>(), changes(working, at(agent(State.Finished)), openPane = 11).filterIsInstance<Raise>())
        assertEquals(listOf(Clear(11)), changes(waiting, at(agent(State.Waiting, "And this?")), openPane = 11))
        assertEquals(1, changes(working, waiting, openPane = 99).size)
    }

    @Test
    fun `only a command over a minute is told`() {
        fun ended(after: Long, state: State = State.Finished, kind: Kind = Kind.Command) =
            changes(at(command(State.Running, NOW, kind)), at(command(state, NOW + after, kind))).filterIsInstance<Raise>()

        assertEquals(0, ended(60).size)
        assertEquals(Says.CommandEnded("all passed", failed = false), ended(61).single().notice.says)
        assertEquals(Says.CommandEnded("all passed", failed = true), ended(61, State.Failed).single().notice.says)
        assertEquals(1, ended(61, State.Idle, Kind.Shell).size)
        val unknown = changes(at(command(State.Running, null)), at(command(State.Finished, NOW)))
        assertEquals(emptyList<Raise>(), unknown.filterIsInstance<Raise>())
    }

    @Test
    fun `several panes change at once`() {
        val before = at(agent(State.Working), agent(State.Waiting, "A?", id = 21), agent(State.Working, id = 31))
        val after = at(agent(State.Waiting, "B?"), agent(State.Working, id = 21), agent(State.Finished, id = 31))
        val changes = changes(before, after)
        assertEquals(setOf(11L, 31L), changes.filterIsInstance<Raise>().map { it.pane }.toSet())
        assertEquals(listOf(Clear(21)), changes.filterIsInstance<Clear>())
    }

    @Test
    fun `an answer only goes to the question that was read`() {
        val asked = at(agent(State.Waiting, SampleAsks.Migration.question), asks = mapOf(11L to SampleAsks.Migration))
        val key = asked.waitingNotices().single().questionKey
        assertNotNull(asked.answerable(11, key))
        assertNull(working.answerable(11, key))
        assertNull(at(agent(State.Waiting, "Another?")).answerable(11, key))
        // The same words about another command.
        val other = SampleAsks.Migration.copy(command = "pnpm db:drop")
        assertNull(at(agent(State.Waiting, other.question), asks = mapOf(11L to other)).answerable(11, key))
        assertNull(at(agent(State.Waiting, SampleAsks.Migration.question, since = NOW + 9)).answerable(11, key))
    }

    @Test
    fun `a risky command is never answerable from a notification`() {
        val risky = at(agent(State.Waiting, SampleAsks.Push.question), asks = mapOf(11L to SampleAsks.Push))
        assertNull(risky.answerable(11, risky.waitingNotices().single().questionKey))
    }
}
