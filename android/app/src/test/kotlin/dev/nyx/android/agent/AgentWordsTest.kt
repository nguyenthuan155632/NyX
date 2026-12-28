package dev.nyx.android.agent

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.AskedBy
import dev.nyx.android.words.clockTime
import dev.nyx.android.words.phoneWords
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AgentWordsTest {
    private val words = phoneWords()
    private fun status(status: AgentStatus, place: String? = "api-server") = statusLine(status, place, words)

    @Test
    fun `every status has its words`() {
        assertEquals(StatusLine("Opening", StatusTone.Quiet), status(AgentStatus.Loading))
        assertEquals(StatusLine("Ready in api-server", StatusTone.Quiet), status(AgentStatus.Ready))
        assertEquals(StatusLine("Working in api-server", StatusTone.Working), status(AgentStatus.Working("Editing a.ts")))
        assertEquals(StatusLine("Waiting for you", StatusTone.Waiting), status(AgentStatus.Waiting))
        assertEquals(StatusLine("Finished", StatusTone.Finished), status(AgentStatus.Finished))
        assertEquals(StatusLine("Stopped", StatusTone.Stopped), status(AgentStatus.Stopped("It crashed.")))
    }

    @Test
    fun `work that takes longer says how long`() {
        fun after(seconds: Long) = statusLine(AgentStatus.Working(), "web", words, since = 1_000, now = 1_000 + seconds).text
        assertEquals("Working in web", after(30))
        assertEquals("Working in web · 2 min", after(150))
    }

    @Test
    fun `a new session says what it has of this one, as far as that is known`() {
        fun like(info: AgentInfo?, folder: String? = null) = sessionLike(info, folder, words).replace('\u00A0', ' ')
        val all = AgentInfo("Fable 5.2", "high", 14, "$0.32", "bypass permissions", "~/work/nyx", "main")
        assertEquals("Fable 5.2 · high effort · bypass permissions · in nyx", like(all, "~/elsewhere"))
        assertEquals("Fable 5.2 · in web", like(AgentInfo("Fable 5.2", mode = "default"), "~/code/web/"))
        assertEquals("GPT 5.5 · plan mode", like(AgentInfo("GPT 5.5", mode = "plan")))
        assertEquals("High effort · in ~", like(AgentInfo(effort = "high"), "~"))
        assertEquals("In /", like(null, "/"))
        assertEquals("Like this one, in a new tab", like(null))
        assertEquals("Like this one, in a new tab", like(AgentInfo("", " ", mode = "", cwd = ""), ""))
    }

    @Test
    fun `without a place the status stands alone`() {
        assertEquals("Working", status(AgentStatus.Working(), null).text)
        assertEquals("Ready", status(AgentStatus.Ready, " ").text)
    }

    @Test
    fun `without the link it tells what was seen last`() {
        fun last(status: AgentStatus?) = status(AgentStatus.ReadOnly(status))
        assertEquals(StatusLine("Last seen waiting for you", StatusTone.Quiet), last(AgentStatus.Waiting))
        assertEquals("Last seen working", last(AgentStatus.Working("x")).text)
        assertEquals("Not connected", last(AgentStatus.Loading).text)
        assertEquals("Not connected", last(null).text)
    }

    private fun permission(tool: String, command: String? = null) =
        askTitle("claude", AgentAsk.Permission("1", "Go on?", tool, command), words)

    @Test
    fun `an ask says what it is about`() {
        assertEquals("claude wants to run a command", permission("Bash", "pnpm test"))
        assertEquals("claude wants to push", permission("Bash", "git push --force origin main"))
        assertEquals("claude wants to change a file", permission("Edit"))
        assertEquals("claude wants to use the web", permission("WebFetch"))
        assertEquals("claude wants to use mcp__db__query", permission("mcp__db__query"))
        assertEquals("claude wants to do something", permission(""))
        assertEquals("codex asks you to choose", askTitle("codex", AgentAsk.Choice("1", "Which?", emptyList()), words))
    }

    @Test
    fun `a question of a subagent has its name`() {
        val ask = AgentAsk.Permission("1", "May I?", "Bash", "ls", agent = AskedBy("Read the cart"))
        assertEquals("Read the cart wants to run a command", askTitle("claude", ask, words))
        assertEquals("Read the cart asks: May I?", ask.saying(ask.question, words))
        assertEquals("May I?", ask.copy(agent = null).saying("May I?", words))
    }

    @Test
    fun `what it runs with is said as far as it is known`() {
        val info = AgentInfo("Opus 5.6", "high", 14, "$0.32", "plan", "~/api", "main")
        assertEquals("Opus 5.6 · high · 14 % · $0.32", info.line(words))
        assertEquals("Opus 5.6 · 14 %", info.shortLine(words))
        assertEquals("plan", info.unusualMode)
        assertEquals("0 %", AgentInfo(contextPct = 0).line(words))
        assertEquals("GPT 5.5", AgentInfo("GPT 5.5", mode = "default").line(words))
        assertEquals(null, AgentInfo(mode = "default").unusualMode)
        assertEquals(null, AgentInfo(cwd = "~/api").line(words))
    }

    @Test
    fun `a missed ask says since when`() {
        assertEquals("claude was waiting at 14:32", missedAskTitle("claude", "14:32", words))
        assertEquals("claude was waiting", missedAskTitle("claude", null, words))
        val time = 1_800_000_000L
        assertEquals("17:00", clockTime(time, ZoneId.of("Asia/Tokyo"), hours24 = true))
        assertEquals("5:00 PM", clockTime(time, ZoneId.of("Asia/Tokyo"), hours24 = false))
    }

    @Test
    fun `only an agent that listens takes replies`() {
        val yes = listOf(AgentStatus.Ready, AgentStatus.Working(), AgentStatus.Waiting, AgentStatus.Finished)
        val no = listOf(AgentStatus.Loading, AgentStatus.Stopped(), AgentStatus.ReadOnly(), AgentStatus.Unavailable)
        assertEquals(yes, (yes + no).filter { it.takesReplies() })
    }
}
