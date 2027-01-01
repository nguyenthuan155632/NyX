package dev.nyx.android.notify

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Pane.Kind
import dev.nyx.android.link.Pane.State
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleConversation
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
    private val migration = SampleConversation.permission(NOW)
    private val push = SampleConversation.risky(NOW)

    private fun agent(state: State, question: String? = null, detail: String? = null, since: Long = NOW, id: Long = 11) =
        Pane(id, "claude", Kind.Agent, state, detail, since, question)

    private fun command(state: State, since: Long?, kind: Kind = Kind.Command) =
        Pane(12, "tests", kind, state, "all passed", since)

    private fun at(vararg panes: Pane, asks: Map<Long, AgentAsk> = emptyMap()) = Snapshot(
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
        wasOpen: Long? = null,
    ) = noticeChanges(before, after, choices, openPane, wasOpen)

    private fun asking(ask: AgentAsk) = at(agent(State.Waiting, ask.question), asks = mapOf(11L to ask))

    private val working = at(agent(State.Working))
    private val waiting = at(agent(State.Waiting, "Run it?"))

    @Test
    fun `an agent that is kept on the Mac is told, but not answered here`() {
        val kept = at(agent(State.Waiting, detail = Pane.KEPT), asks = mapOf(11L to migration))
        val notice = (changes(working, kept).single() as Raise).notice
        assertEquals(Says.Asks(null, kept = true), notice.says)
    }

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
        val detailed = at(agent(State.Waiting, push.question), asks = mapOf(11L to push))
        val plain = at(agent(State.Waiting, push.question))
        val change = changes(plain, detailed).single() as Raise
        assertEquals(false, change.alert)
        assertEquals(push, (change.notice.says as Says.Asks).ask)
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
        val stale = at(agent(State.Waiting, "Delete it?"), asks = mapOf(11L to migration))
        assertEquals(Says.Asks("Delete it?", null), (changes(working, stale).single() as Raise).notice.says)
    }

    private fun dialog(question: String) = at(agent(State.Waiting, question).copy(hasDialog = true))

    @Test
    fun `a dialog in the terminal is told once, and nothing is typed into it`() {
        val open = dialog("dialog open")
        val change = changes(working, open).single() as Raise
        assertEquals(true to Says.Asks(null, dialog = true), change.alert to change.notice.says)
        assertEquals("the same in other words", emptyList<NoticeChange>(), changes(open, dialog("permission prompt")))
        assertEquals(false, (changes(open, dialog("Claude needs your permission")).single() as Raise).alert)
        assertEquals("what it asks is known now", false, (changes(open, asking(migration)).single() as Raise).alert)
        assertEquals("another question", true, (changes(asking(migration), open).single() as Raise).alert)
        assertNull(open.answerable(11, change.notice.questionKey))
    }

    /** Nothing tells them apart but the words: the agent waits all the time, since the same moment. */
    @Test
    fun `a question that comes after a dialog is news, and a dialog without a sentence is not`() {
        val trust = dialog("Do you trust this folder?")
        for (next in listOf(asking(migration), at(agent(State.Waiting, "And this?")), dialog("Claude needs your permission"))) {
            assertTrue((changes(trust, next).single() as Raise).alert)
        }
        assertEquals(false, (changes(trust, dialog("dialog open")).single() as Raise).alert)
        assertEquals(emptyList<NoticeChange>(), changes(trust, trust))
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
    fun `a question that is left unanswered on its page is told quietly`() {
        val left = changes(waiting, waiting, wasOpen = 11).single() as Raise
        assertEquals(Says.Asks("Run it?"), left.notice.says)
        assertEquals(false, left.alert)
        assertEquals(emptyList<NoticeChange>(), changes(waiting, waiting, openPane = 11, wasOpen = 11))
        assertEquals(emptyList<NoticeChange>(), changes(waiting, waiting, openPane = 11))
        assertEquals(emptyList<NoticeChange>(), changes(waiting, waiting, NotificationChoices(needsAnswer = false), wasOpen = 11))
        assertEquals(emptyList<NoticeChange>(), changes(working, working, wasOpen = 11))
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
        val asked = at(agent(State.Waiting, migration.question), asks = mapOf(11L to migration))
        val key = asked.waitingNotices().single().questionKey
        assertNotNull(asked.answerable(11, key))
        assertNull(working.answerable(11, key))
        assertNull(at(agent(State.Waiting, "Another?")).answerable(11, key))
        // The same words, asked again.
        assertNull(asking(migration.copy(id = "next")).answerable(11, key))
        assertNull(at(agent(State.Waiting, migration.question)).answerable(11, key))
    }

    @Test
    fun `a question known by its words only is told from the next by its beginning`() {
        val key = waiting.waitingNotices().single().questionKey
        assertNotNull(waiting.answerable(11, key))
        assertNull(at(agent(State.Waiting, "Run it?", since = NOW + 9)).answerable(11, key))
    }

    @Test
    fun `the next ask in the same words is news`() {
        val change = changes(asking(migration), asking(migration.copy(id = "next"))).single() as Raise
        assertTrue(change.alert)
    }

    @Test
    fun `an ask that is gone before its pane changes leaves the notice as it is`() {
        val answered = at(agent(State.Waiting, migration.question))
        assertEquals(emptyList<NoticeChange>(), changes(asking(migration), answered))
        assertEquals(listOf(Clear(11)), changes(answered, working))
    }

    @Test
    fun `an agent leads to its conversation, anything else to its terminal`() {
        assertEquals(OpenRequest.Agent(1, 2, 11), (changes(working, waiting).single() as Raise).notice.target)
        val ended = changes(at(command(State.Running, NOW)), at(command(State.Failed, NOW + 600))).single() as Raise
        assertEquals(OpenRequest.Terminal(1, 2, 12), ended.notice.target)
    }

    @Test
    fun `a risky command is never answerable from a notification`() {
        val risky = at(agent(State.Waiting, push.question), asks = mapOf(11L to push))
        assertNull(risky.answerable(11, risky.waitingNotices().single().questionKey))
    }
}
