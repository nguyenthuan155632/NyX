package dev.nyx.android.link.real

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.AgentTarget
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.Feature
import dev.nyx.android.link.GitDiscarded
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Repo
import dev.nyx.android.link.StepDetail
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermShot
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.Unheard
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The terminals, conversations, repositories and reviews of a real Mac, on one session after the other. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class InsideTest {
    private val mac = ScriptedMac().apply { devices += "device 1" }
    private val problems = mutableListOf<String>()

    private fun with(test: suspend TestScope.(RustLink) -> Unit) = runTest {
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(ScriptedMac.NAME)))
        val link = RustLink(
            mac, store, ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false),
            backgroundScope, now = { NOW },
        )
        backgroundScope.launch { link.problems.collect { problems += it } }
        test(link)
    }

    private fun TestScope.pass(ms: Long = 100) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private fun ok(json: String): Answer<JsonElement> = CoreJson.reply("""{"ok":true,"result":$json}""")

    private fun no(why: String) = Answer.Failed(CoreError(CoreError.REFUSED, why))

    private fun screen(text: String, top: Long = 0) =
        TermScreen(80, 24, listOf(TermLine(listOf(TermRun(text)))), top = top, historySize = top.toInt())

    private fun screenJson(text: String) =
        """{"cols":80,"rows":24,"top":0,"lines":[{"runs":[{"text":"$text"}]}],"historySize":0,"revision":1,
            "cursor":{"row":0,"col":2,"shape":"Block","blinking":true,"visible":true}}"""

    private val TerminalSession.text get() = screen.value?.lines?.firstOrNull()?.runs?.firstOrNull()?.text

    private fun terminals(open: String = "one") {
        mac.replies = {
            when (it) {
                is Request.TermOpen -> ok(screenJson(open))
                else -> ok("null")
            }
        }
    }

    private inline fun <reified T : Request> asked() = mac.requests.filterIsInstance<T>()

    /** An upload to the same agent has the terminal for as long as it takes. */
    @Test
    fun `keys and texts that the Mac refuses are told in its words, and a reply comes back`() = with { link ->
        val busy = "something else is on its way to this agent: try again in a moment"
        val full = "NyX is still busy with what phones asked for before: try again shortly"
        val pane = RustTerminalLink(link.wire).open(7)
        val talk = RustAgentLink(link.wire).open(7)
        pass()
        for (why in listOf(busy, full)) {
            mac.replies = { no(why) }
            problems.clear()
            pane.type("ls")
            pass()
            pane.key(TermKey.Enter)
            pass()
            pane.paste("a text")
            pass()
            talk.reply("Look at this")
            pass()
            assertEquals(listOf("type", "press Enter", "paste", "send the reply").map { "Couldn’t $it: $why." }, problems)
            assertEquals(Unsent("Look at this"), talk.unsent.value)
            talk.takeUnsent()
        }
    }

    @Test
    fun `a terminal is live, and lives through a lost connection`() = with { link ->
        terminals("one")
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        assertEquals(Feature.entries.toSet(), link.features.value)
        assertEquals(TermStatus.Live, pane.status.value)
        assertEquals("one", pane.text)
        mac.send(Event.Term(7, screen("two")))
        mac.send(Event.Term(8, screen("of another pane")))
        pass()
        assertEquals("two", pane.text)

        mac.vanish()
        pass()
        assertEquals(TermStatus.ReadOnly(NOW), pane.status.value)
        assertEquals("two", pane.text)
        pane.type("lost")
        pass()
        assertTrue(asked<Request.TermType>().isEmpty())

        terminals("three")
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals(TermStatus.Live, pane.status.value)
        assertEquals("three", pane.text)
        assertTrue("typed for the old session", asked<Request.TermType>().isEmpty())
    }

    @Test
    fun `two who look at a pane open it once, and the last one closes it`() = with { link ->
        terminals()
        val terminals = RustTerminalLink(link.wire)
        val (one, two) = List(2) { terminals.open(7) }
        pass()
        assertEquals(1, asked<Request.TermOpen>().size)
        one.close()
        one.close()
        pass()
        assertTrue(asked<Request.TermClose>().isEmpty())
        assertEquals(TermStatus.Live, two.status.value)
        two.close()
        pass()
        assertEquals(1, asked<Request.TermClose>().size)
        // Left and entered again at once, as when the phone is turned.
        val three = terminals.open(7)
        pass()
        three.close()
        val four = terminals.open(7)
        pass()
        mac.send(Event.Term(7, screen("news")))
        pass()
        assertEquals("news", four.text)
    }

    @Test
    fun `what is typed while a request is on its way goes in one, in order`() = with { link ->
        terminals()
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        mac.requestMs = 50
        pane.type("l")
        runCurrent()
        pane.type("s")
        pane.type(" -")
        pane.type("l")
        pane.key(TermKey.Enter)
        pane.type("x")
        pass(1_000)
        val sent = mac.requests.filter { it is Request.TermType || it is Request.TermKeyPress }
        assertEquals(
            listOf(
                Request.TermType(7, "l"),
                Request.TermType(7, "s -l"),
                Request.TermKeyPress(7, TermKey.Enter, ctrl = false, alt = false, shift = false),
                Request.TermType(7, "x"),
            ),
            sent,
        )
    }

    @Test
    fun `what waits goes at once, and a key that is let go does not run on`() = with { link ->
        terminals()
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        mac.requestMs = 1_000
        pane.key(TermKey.Backspace)
        runCurrent()
        // The keyboard rewrites a word, and then its delete key is held down for a while.
        repeat(5) { pane.key(TermKey.Backspace) }
        pane.type("tiếng")
        repeat(40) { pane.key(TermKey.Backspace, again = true) }
        pass(2_100)
        assertEquals("one round trip for the first, one for the rest", listOf(1, 10), mac.batches)
        assertEquals(1 + 5 + 4, asked<Request.TermKeyPress>().size)
        // The next hold is not counted against what was sent by then.
        repeat(3) { pane.key(TermKey.Left, again = true) }
        pass(2_000)
        assertEquals(3, asked<Request.TermKeyPress>().count { it.key == TermKey.Left })
    }

    @Test
    fun `after a piece that was lost the rest is not typed`() = with { link ->
        mac.replies = { if (it is Request.TermOpen) ok(screenJson("$")) else if (it is Request.TermType) no("no") else ok("null") }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        mac.requestMs = 50
        pane.type("rm -r build")
        runCurrent()
        pane.type("/cache")
        pane.key(TermKey.Enter)
        pass(1_000)
        assertEquals(1, asked<Request.TermType>().size)
        assertTrue(asked<Request.TermKeyPress>().isEmpty())
        assertEquals(listOf("Couldn’t type: no."), problems)
    }

    @Test
    fun `long text goes in pieces that keep every character whole`() {
        val text = "a".repeat(999) + "🎉" + "b".repeat(1_500)
        val pieces = text.pieces(1_000)
        assertEquals(text, pieces.joinToString(""))
        assertEquals(listOf(999, 1_000, 502), pieces.map { it.length })
    }

    @Test
    fun `the history is read in pages, and lines of another place are not taken`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.TermOpen -> ok(screenJson("$"))
                is Request.TermHistory -> {
                    val first = maxOf(100, it.before - it.count)
                    val lines = (first until it.before).joinToString(",") { n -> """{"runs":[{"text":"$n"}]}""" }
                    ok("""{"first":$first,"lines":[$lines]}""")
                }
                else -> ok("null")
            }
        }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        val lines = pane.history(before = 1_000, count = 800)!!.lines
        assertEquals("200", lines.first().runs.single().text)
        assertEquals("999", lines.last().runs.single().text)
        assertEquals(800, lines.size)
        assertEquals(100, pane.history(before = 200, count = 800)!!.lines.size)
        mac.replies = { ok("""{"first":5,"lines":[]}""") }
        assertTrue(pane.history(before = 1_000, count = 10)!!.lines.isEmpty())
        mac.replies = { no("busy") }
        assertNull("it can be asked for again", pane.history(before = 1_000, count = 10))
    }

    @Test
    fun `pictures of the history keep their lines, and those that were too many are asked for`() = with { link ->
        fun told(row: Int) = """{"id":"at $row","row":$row,"col":2,"rows":3,"cols":4,"width":30,"height":20}"""
        mac.replies = {
            when (it) {
                is Request.TermOpen -> ok(screenJson("$"))
                is Request.TermHistory -> {
                    val first = it.before - it.count
                    // One in every tenth line, and only three are told of.
                    val all = (first until it.before).filter { line -> line % 10 == 0L }.map { line -> (line - first).toInt() }
                    val left = all.getOrNull(3)?.let { row -> ""","picturesLeftOut":{"count":${all.size - 3},"row":$row,"col":2}""" }.orEmpty()
                    val lines = List(it.count) { """{"runs":[]}""" }.joinToString(",")
                    ok("""{"first":$first,"lines":[$lines],"pictures":[${all.take(3).joinToString(",", transform = ::told)}]$left}""")
                }
                else -> ok("null")
            }
        }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        val history = pane.history(before = 1_000, count = 100)!!
        assertEquals((900L..990L step 10).toList(), history.pictures.map { history.first + it.row })
        assertEquals(null, history.picturesLeftOut)
        assertEquals(4, asked<Request.TermHistory>().size)
    }

    @Test
    fun `a picture that is gone is told apart from one that could not be read now`() = with { link ->
        terminals()
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        mac.replies = { ok("""{"mime":"image/png","data":"AQID","width":3,"height":1}""") }
        assertEquals(listOf<Byte>(1, 2, 3), (pane.picture("a", 640) as TermShot.Ready).picture.bytes.toList())
        assertEquals(Request.TermPicture(7, "a", 640), mac.requests.last())
        mac.replies = { no("this picture is not in the terminal any more") }
        assertTrue((pane.picture("a", 640) as TermShot.Failed).gone)
        mac.replies = { no("NyX is still busy with what phones asked for before: try again shortly") }
        assertFalse((pane.picture("a", 640) as TermShot.Failed).gone)
        assertTrue("nothing is said of it", problems.isEmpty())
    }

    @Test
    fun `a pane that ends or never was says so`() = with { link ->
        terminals()
        val links = RustTerminalLink(link.wire)
        val pane = links.open(7)
        pass()
        mac.send(Event.TermEnded(7, TermStatus.Failed("The shell stopped.")))
        pass()
        assertEquals(TermStatus.Failed("The shell stopped."), pane.status.value)
        mac.replies = { no("there is no such pane") }
        val none = links.open(9)
        pass()
        assertEquals(TermStatus.Closed, none.status.value)
    }

    @Test
    fun `a pane is closed only when nothing runs in it, or by force`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.TermOpen -> ok(screenJson("$"))
                is Request.PaneClose -> ok(if (it.force) """{"type":"closed"}""" else """{"type":"running","command":"pnpm dev"}""")
                else -> ok("null")
            }
        }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        assertEquals(CloseAnswer.Running("pnpm dev"), pane.closePane(force = false))
        assertEquals(CloseAnswer.Closed, pane.closePane(force = true))
        assertEquals(Request.PaneClose(7, true), mac.requests.last())
        assertFalse("a Mac from before gets what it knows", "listed" in CoreJson.write(mac.requests.last()))
        pane.split(right = true)
        pane.resize(10, 10)
        pass()
        assertEquals(Request.PaneSplit(7, right = true), mac.requests.last())
    }

    @Test
    fun `by force only what was listed is closed`() = with { link ->
        mac.replies = {
            when {
                it !is Request.PaneClose -> ok("null")
                it.listed == "b2" -> ok("""{"type":"closed"}""")
                else -> ok("""{"type":"running","command":"vim","listed":"${if (it.force) "b2" else "a1"}"}""")
            }
        }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        assertEquals(CloseAnswer.Running("vim", "a1"), pane.closePane(force = false))
        assertEquals(CloseAnswer.Running("vim", "b2"), pane.closePane(force = true, "a1"))
        assertEquals("""{"t":"pane_close","pane":7,"force":true,"listed":"a1"}""", CoreJson.write(mac.requests.last()))
        assertEquals(CloseAnswer.Closed, pane.closePane(force = true, "b2"))
    }

    @Test
    fun `a terminal that an editor took the place of is there again when that ends`() = with { link ->
        terminals()
        pass()
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        fun isNow(kind: Pane.Kind) {
            val shell = Pane(7, "shell", kind, Pane.State.Idle)
            mac.send(Event.Changed(Workspace(listOf(Window(1, 1, listOf(Tab(2, "web", null, null, Layout.Leaf(7), listOf(shell))))))))
            pass()
        }
        isNow(Pane.Kind.Shell)
        isNow(Pane.Kind.Editor)
        mac.send(Event.TermEnded(7, TermStatus.Closed))
        pass()
        assertEquals(TermStatus.Closed, pane.status.value)
        val before = asked<Request.TermOpen>().size
        isNow(Pane.Kind.Editor)
        assertEquals(before, asked<Request.TermOpen>().size)
        isNow(Pane.Kind.Shell)
        assertEquals(TermStatus.Live, pane.status.value)
        // One that ended by itself stays as it is.
        mac.send(Event.TermEnded(7, TermStatus.Closed))
        pass()
        isNow(Pane.Kind.Shell)
        assertEquals(TermStatus.Closed, pane.status.value)
    }

    private val ask = AgentAsk.Permission("ask 1", "Run it?", "Bash", "pnpm test")
    private val step = AgentItem.Step("s1", AgentItem.Step.Kind.Edit, "Edited a.ts")

    private fun talk(vararg items: AgentItem, ask: AgentAsk? = null) =
        Conversation(if (ask == null) AgentStatus.Working("Thinking") else AgentStatus.Waiting, items.toList(), ask)

    private fun TestScope.conversation(link: RustLink): AgentSession {
        val session = RustAgentLink(link.wire).open(7)
        pass()
        return session
    }

    @Test
    fun `a conversation follows the agent and keeps what was read of it`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok(
                    """{"status":{"type":"working","activity":"Editing"},"ask":null,"items":[
                        {"type":"prompt","id":"p1","text":"Fix it"},
                        {"type":"step","id":"s1","kind":"Edit","title":"Edited a.ts","added":2}]}""",
                )
                is Request.AgentDetail -> ok("""{"type":"diff","lines":[{"kind":"Added","text":"x","number":3}]}""")
                is Request.AgentOlder -> ok("""{"items":[{"type":"prompt","id":"p0","text":"Before"}],"more":false}""")
                else -> ok("null")
            }
        }
        val session = conversation(link)
        assertEquals(AgentStatus.Working("Editing"), session.status.value)
        assertEquals(listOf("p1", "s1"), session.items.value.map { it.id })
        session.detail("s1")
        pass()
        assertTrue((session.items.value.last() as AgentItem.Step).detail is StepDetail.Diff)
        repeat(2) {
            session.older()
            pass()
        }
        assertEquals(listOf("p0", "p1", "s1"), session.items.value.map { it.id })
        assertEquals("nothing is before the first", 1, asked<Request.AgentOlder>().size)

        // The first one made room, the step is another now, and its detail is read once more.
        mac.send(Event.Agent(7, talk(step.copy(result = "done"), AgentItem.Message("m1", "Done"))))
        pass()
        assertEquals(listOf("p0", "p1", "s1", "m1"), session.items.value.map { it.id })
        assertTrue((session.items.value[2] as AgentItem.Step).detail is StepDetail.Diff)
        assertEquals(2, asked<Request.AgentDetail>().size)

        mac.send(Event.Agent(7, talk(AgentItem.Prompt("q1", "New")), reset = true))
        pass()
        assertEquals(listOf("q1"), session.items.value.map { it.id })
        mac.vanish()
        pass()
        assertEquals(AgentStatus.ReadOnly(AgentStatus.Working("Thinking")), session.status.value)
        assertEquals(listOf("q1"), session.items.value.map { it.id })
    }

    @Test
    fun `what was read further up stays when the same conversation is told anew`() = with { link ->
        fun prompts(vararg ids: Int) = ids.joinToString(",") { """{"type":"prompt","id":"p$it","text":"Text $it"}""" }
        var newest = prompts(3, 4)
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"finished"},"ask":null,"items":[$newest]}""")
                is Request.AgentOlder -> ok("""{"items":[${prompts(1, 2)}],"more":false}""")
                else -> ok("null")
            }
        }
        val session = conversation(link)
        fun ids() = session.items.value.joinToString("") { it.id }
        session.older()
        pass()
        assertEquals("p1p2p3p4", ids())
        // The connection was away for a while.
        newest = prompts(4, 5)
        mac.vanish()
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals("p1p2p3p4p5", ids())
        // One that waited was taken back.
        mac.send(Event.Agent(7, talk(AgentItem.Prompt("p4", "Text 4")), reset = true))
        pass()
        assertEquals("p1p2p3p4", ids())
        mac.send(Event.Agent(7, talk(AgentItem.Prompt("p4", "In another conversation")), reset = true))
        pass()
        assertEquals("p4", ids())
        session.older()
        pass()
        assertEquals("p1p2p4", ids())
    }

    @Test
    fun `a subagent is read beside its agent, and let go of`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"working"},"ask":null,"agents_running":1,"items":[{"type":"prompt","id":"p1","text":"Go"}]}""")
                is Request.AgentSub -> ok("""{"status":{"type":"working"},"ask":null,"items":[{"type":"prompt","id":"c1","text":"Read"}]}""")
                is Request.AgentDetail -> ok("""{"type":"output","text":"found"}""")
                is Request.AgentOlder -> ok("""{"items":[],"more":false}""")
                else -> ok("null")
            }
        }
        val agents = RustAgentLink(link.wire)
        val parent = agents.open(7)
        val sub = agents.openSub(7, "t1")
        pass()
        assertEquals(1, parent.agentsRunning.value)
        assertEquals(listOf("c1"), sub.items.value.map { it.id })
        mac.send(Event.SubAgent(7, "t1", talk(AgentItem.Prompt("c1", "Read"), step)))
        mac.send(Event.SubAgent(7, "t9", talk(AgentItem.Message("x", "of another"))))
        pass()
        assertEquals(listOf("p1"), parent.items.value.map { it.id })
        assertEquals(listOf("c1", "s1"), sub.items.value.map { it.id })
        sub.detail("s1")
        sub.older()
        pass()
        assertEquals(Request.AgentDetail(7, "s1", "t1"), asked<Request.AgentDetail>().single())
        assertEquals("t1", asked<Request.AgentOlder>().single().sub)
        sub.close()
        pass()
        assertEquals(listOf(Request.AgentSubClose(7, "t1")), asked<Request.AgentSubClose>())
        assertEquals(emptyList<Request>(), asked<Request.AgentClose>())
    }

    @Test
    fun `a subagent that ends far above the newest does not work forever`() = with { link ->
        fun team(state: String) =
            """{"type":"step","id":"t1","kind":"Other","title":"Agent","agent":{"name":"Explore","state":"$state"}}"""
        var state = "running"
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"working"},"ask":null,"agents_running":1,"items":[${team("running")},{"type":"message","id":"m1","markdown":"A"}]}""")
                is Request.AgentOlder -> ok("""{"items":[${team(state)}],"more":true}""")
                else -> ok("null")
            }
        }
        val session = conversation(link)
        fun agent() = (session.items.value.first { it.id == "t1" } as AgentItem.Step).agent?.state
        val later = arrayOf<AgentItem>(AgentItem.Message("m1", "A"), AgentItem.Message("m2", "B"))
        mac.send(Event.Agent(7, talk(*later).copy(agentsRunning = 1)))
        pass()
        assertEquals("nothing ended", 0, asked<Request.AgentOlder>().size)
        assertEquals(SubAgent.State.Running, agent())

        state = "done"
        mac.send(Event.Agent(7, talk(*later).copy(agentsRunning = 0)))
        pass()
        assertEquals(Request.AgentOlder(7, "m1", 1), asked<Request.AgentOlder>().single())
        assertEquals(SubAgent.State.Done, agent())
        assertEquals(listOf("t1", "m1", "m2"), session.items.value.map { it.id })
    }

    @Test
    fun `one that ends as another begins is not missed`() = with { link ->
        fun team(id: String, state: String) = """{"type":"step","id":"$id","kind":"Other","title":"Agent","agent":{"name":"$id","state":"$state"}}"""
        var state = "running"
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"working"},"ask":null,"agents_running":1,"items":[${team("t1", "running")},{"type":"message","id":"m1","markdown":"A"}]}""")
                is Request.AgentOlder -> ok("""{"items":[${team("t1", state)}],"more":true}""")
                else -> ok("null")
            }
        }
        val session = conversation(link)
        fun agent() = (session.items.value.first { it.id == "t1" } as AgentItem.Step).agent?.state
        val m1 = AgentItem.Message("m1", "A")
        mac.send(Event.Agent(7, talk(m1).copy(agentsRunning = 1)))
        pass()
        assertEquals(SubAgent.State.Running, agent())
        state = "done"
        mac.send(Event.Agent(7, talk(m1, CoreJson.read<AgentItem>(kotlinx.serialization.json.Json.parseToJsonElement(team("t2", "running")))).copy(agentsRunning = 1)))
        pass()
        assertEquals(SubAgent.State.Done, agent())
    }

    @Test
    fun `hundreds of subagents that end far above are read by the page`() = with { link ->
        val ended = mutableSetOf<Int>()
        fun team(n: Int) = """{"type":"step","id":"t$n","kind":"Other","title":"Agent","agent":{"name":"$n","state":"${if (n in ended) "done" else "running"}"}}"""
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"working"},"ask":null,"agents_running":450,"items":[${(0 until 450).joinToString { n -> team(n) }},{"type":"message","id":"m1","markdown":"A"}]}""")
                is Request.AgentOlder -> {
                    val end = if (it.before == "m1") 450 else it.before.drop(1).toInt()
                    ok("""{"items":[${(maxOf(0, end - it.count) until end).joinToString { n -> team(n) }}],"more":false}""")
                }
                else -> ok("null")
            }
        }
        val session = conversation(link)
        fun working() = session.items.value.count { (it as? AgentItem.Step)?.agent?.state == SubAgent.State.Running }
        for (n in 0 until 450) {
            ended += n
            mac.send(Event.Agent(7, talk(AgentItem.Message("m1", "A"), AgentItem.Message("m2", "B")).copy(agentsRunning = 449 - n)))
        }
        repeat(5) { pass() }
        assertEquals(0, working())
        assertTrue("${asked<Request.AgentOlder>().size}", asked<Request.AgentOlder>().size < 30)
    }

    @Test
    fun `what the Mac tells once more is not there twice`() = with { link ->
        val (a, b, c) = listOf("a", "b", "c").map { AgentItem.Message(it, it) }
        mac.replies = { if (it is Request.AgentOpen) ok("""{"status":{"type":"finished"},"ask":null,"items":[]}""") else ok("null") }
        val session = conversation(link)
        for (items in listOf(arrayOf(a, b), arrayOf(b, c), arrayOf(a, b, b))) {
            mac.send(Event.Agent(7, talk(*items)))
            pass()
        }
        assertEquals(listOf("a", "b"), session.items.value.map { it.id })
        // It goes by a second time.
        mac.send(Event.Agent(7, talk(b, c)))
        pass()
        assertEquals(listOf("a", "b", "c"), session.items.value.map { it.id })
    }

    @Test
    fun `a step that could not be read is not taken for what it printed, and is read when it is opened again`() = with { link ->
        val opened = ok("""{"status":{"type":"finished"},"ask":null,"items":[{"type":"step","id":"s1","kind":"Run","title":"Ran it"}]}""")
        mac.replies = { if (it is Request.AgentOpen) opened else Answer.Failed(CoreError(CoreError.CLOSED)) }
        val session = conversation(link)
        fun detail() = (session.items.value.single() as AgentItem.Step).detail
        session.detail("s1")
        pass()
        assertEquals(StepDetail.Unread("Couldn’t read this step: the connection was lost."), detail())
        mac.replies = { ok("""{"type":"output","text":"25 passed"}""") }
        session.detail("s1")
        pass()
        assertEquals(StepDetail.Output("25 passed"), detail())
    }

    @Test
    fun `why a subagent cannot be read is in the words of the Mac`() = with { link ->
        mac.replies = { if (it is Request.AgentSub) no("only 8 subagents can be open at once") else ok("null") }
        val sub = RustAgentLink(link.wire).openSub(7, "t1")
        pass()
        assertEquals(AgentStatus.Unavailable, sub.status.value)
        assertEquals("only 8 subagents can be open at once", sub.refusal.value)
        mac.send(Event.Agent(7, talk()))
        pass()
        assertEquals(AgentStatus.Unavailable, sub.status.value)
    }

    @Test
    fun `two replies that both fail come back, neither in the place of the other`() = with { link ->
        val session = RustAgentLink(link.wire).open(7)
        pass()
        mac.replies = { no("no") }
        session.reply("First")
        session.reply("Second")
        pass()
        assertEquals(Unsent("First\nSecond"), session.unsent.value)
        session.takeUnsent()
        assertNull(session.unsent.value)
    }

    @Test
    fun `a reply that got no answer may have arrived, and one that never left did not`() = with { link ->
        val session = RustAgentLink(link.wire).open(7)
        pass()
        mac.replies = { Answer.Failed(CoreError(CoreError.CLOSED)) }
        session.reply("Run it")
        pass()
        assertEquals(Unsent("Run it", "Couldn’t send the reply: the connection was lost."), session.unsent.value)
        session.takeUnsent()
        mac.vanish()
        pass()
        session.reply("Run it")
        pass()
        assertEquals(Unsent("Run it"), session.unsent.value)
    }

    @Test
    fun `the commands of an agent, or none from a Mac that has none to tell`() = with { link ->
        val session = RustAgentLink(link.wire).open(7)
        pass()
        mac.replies = {
            ok("""{"commands":[{"name":"/usage","aliases":["/cost"],"about":"Show cost","source":"builtin","opens":"menu"},{"name":"/new","source":"later","opens":"window"}]}""")
        }
        val (usage, new) = checkNotNull(session.commands())
        assertEquals(AgentCommand("/usage", listOf("/cost"), "Show cost", source = "builtin", opens = "menu"), usage)
        assertTrue(usage.opensMenu)
        assertFalse("a word of a later NyX", new.opensMenu)
        assertEquals(Request.AgentCommands(7), asked<Request.AgentCommands>().single())
        mac.replies = { no("unknown request") }
        assertEquals(emptyList<AgentCommand>(), session.commands())
        mac.replies = { Answer.Failed(CoreError(CoreError.TIMED_OUT)) }
        assertNull("nobody knows", session.commands())
    }

    @Test
    fun `it is told when the agent has a reply, and only then`() = with { link ->
        val session = RustAgentLink(link.wire).open(7)
        pass()
        var had = 0
        session.reply("/model") { had++ }
        pass()
        assertEquals(1, had)
        mac.replies = { no("there is no command /mod: it would run /model") }
        session.reply("/mod") { had++ }
        pass()
        assertEquals(1, had)
        assertEquals(Unsent("/mod"), session.unsent.value)
    }

    @Test
    fun `an answer the Mac does not take is told, and the conversation read again`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"waiting"},"items":[],"ask":{"type":"permission","id":"ask 1","question":"Run it?","tool":"Bash"}}""")
                is Request.AgentApprove -> no("it asks something else now")
                is Request.AgentReply -> no("the agent is gone")
                else -> ok("null")
            }
        }
        val session = conversation(link)
        assertEquals("ask 1", session.ask.value?.id)
        mac.requestMs = 50
        val reasons = mutableListOf<String>()
        session.approve("ask 1") { why, _ -> reasons += why }
        runCurrent()
        assertNull("the answer is on its way", session.ask.value)
        pass(1_000)
        assertEquals("ask 1", session.ask.value?.id)
        assertEquals(2, asked<Request.AgentOpen>().size)
        assertEquals(listOf("Couldn’t send the answer: it asks something else now."), problems)
        assertEquals("whoever sent it hears why", problems, reasons)

        session.reply("Do it later")
        pass(1_000)
        assertEquals(Unsent("Do it later"), session.unsent.value)
        session.takeUnsent()
        assertNull(session.unsent.value)
    }

    @Test
    fun `an answer that got no word back is told as one that may have arrived`() = with { link ->
        mac.replies = {
            when (it) {
                is Request.AgentOpen -> ok("""{"status":{"type":"waiting"},"items":[],"ask":{"type":"permission","id":"ask 1","question":"Run it?","tool":"Bash"}}""")
                is Request.AgentApprove -> Answer.Failed(CoreError(CoreError.CLOSED))
                else -> ok("null")
            }
        }
        val told = "Couldn’t send the answer: the connection was lost. This answer may have arrived already. Look before you send it again."
        conversation(link).approve("ask 1")
        pass()
        assertEquals("from its page", listOf(told), problems)
        RustAgentLink(link.wire).answers(7).approve("ask 1")
        pass()
        assertEquals("from outside", listOf(told, told), problems)
    }

    @Test
    fun `what got no word back is told as something that may have been done`() = with { link ->
        val maybe = "It may have been done all the same. Look before you try again."
        mac.replies = { if (it is Request.TermOpen) ok(screenJson("$")) else Answer.Failed(CoreError(CoreError.CLOSED)) }
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        pane.key(TermKey.Enter)
        pass()
        pane.paste("make deploy\n")
        pass()
        val closing = async { pane.closePane(force = false) }
        pass()
        assertEquals(CloseAnswer.Unreachable, closing.await())
        link.newTab(1)
        pass()
        assertEquals(
            listOf("press Enter", "paste", "close the pane", "open a tab").map { "Couldn’t $it: the connection was lost. $maybe" },
            problems,
        )
        problems.clear()
        // What never left was not done.
        mac.vanish()
        pass()
        pane.key(TermKey.Enter)
        link.newTab(2)
        pass(2_000)
        assertEquals(listOf("Couldn’t press Enter: the connection was lost.", "Couldn’t open a tab: the connection was lost.").sorted(), problems.sorted())
    }

    @Test
    fun `a new session gives its pane, or why there is none`() = with { link ->
        val agents = RustAgentLink(link.wire)
        suspend fun TestScope.start(): Long? = async { agents.startLike(7) }.also { pass() }.await()
        pass()
        mac.replies = { if (it is Request.AgentLike) ok("""{"pane":52}""") else ok("null") }
        assertEquals(52L, start())
        assertEquals(listOf(Request.AgentLike(7)), asked<Request.AgentLike>())
        assertEquals(emptyList<String>(), problems)

        mac.replies = { no("this pane is kept on the Mac") }
        assertNull(start())
        mac.replies = { Answer.Failed(CoreError(CoreError.TIMED_OUT)) }
        assertNull(start())
        // What never left was not done.
        mac.vanish()
        pass()
        assertNull(start())
        assertEquals(
            listOf(
                "Couldn’t start a new session: this pane is kept on the Mac.",
                "Couldn’t start a new session: the Mac didn’t reply in time. It may have been done all the same. Look before you try again.",
                "Couldn’t start a new session: the connection was lost.",
            ),
            problems,
        )
    }

    @Test
    fun `a new session that nobody waits for any more is still told of`() = with { link ->
        pass()
        mac.requestMs = 1_000
        mac.replies = { no("there is no room") }
        val waits = launch { RustAgentLink(link.wire).startLike(7) }
        pass()
        waits.cancel()
        pass(2_000)
        assertEquals(listOf("Couldn’t start a new session: there is no room."), problems)
    }

    @Test
    fun `a reply that got as far as the prompt is one that may have arrived`() = with { link ->
        val session = RustAgentLink(link.wire).open(7)
        pass()
        mac.replies = { no("the answer is in the prompt of the agent, but was not sent: that took too long") }
        session.reply("Run it")
        pass()
        assertEquals("Couldn’t send the reply: the answer is in the prompt of the agent, but was not sent: that took too long.", session.unsent.value?.unsure)
    }

    @Test
    fun `a picture is asked for in the size it is shown in`() = with { link ->
        mac.replies = {
            when {
                it is Request.AgentPicture && it.picture == "i9:0" -> ok("""{"mime":"image/png","data":"AQID","width":2,"height":1}""")
                it is Request.AgentPicture && it.picture == "torn" -> ok("""{"mime":"image/png","data":"?"}""")
                it is Request.AgentPicture && it.picture == "slow" -> Answer.Failed(CoreError(CoreError.TIMED_OUT))
                else -> no("this picture is not there any more")
            }
        }
        pass()
        val agents = RustAgentLink(link.wire)
        val read = async { listOf("i9:0", "torn", "slow", "gone").map { agents.picture(7, "i9", it, 512) } }
        pass()
        val (picture, torn, slow, gone) = read.await()
        assertEquals(Request.AgentPicture(7, "i9", "i9:0", 512), asked<Request.AgentPicture>().first())
        assertEquals(listOf<Byte>(1, 2, 3), (picture as Loaded.Ready).value.bytes.toList())
        assertEquals("image/png", picture.value.mime)
        assertFalse((torn as Loaded.Failed).gone)
        assertFalse((slow as Loaded.Failed).gone)
        assertEquals(Loaded.Failed("Couldn’t read the picture: this picture is not there any more.", gone = true), gone)
    }

    @Test
    fun `an answer from outside goes as the Mac takes it`() = with { link ->
        pass()
        val agents = RustAgentLink(link.wire)
        agents.answers(7).approve("ask 1")
        pass()
        assertEquals(Request.AgentApprove(7, "ask 1"), mac.requests.last())
        mac.replies = { no("it asks something else now") }
        val reasons = mutableListOf<String>()
        agents.answers(7).approve("ask 1") { why, _ -> reasons += why }
        pass()
        assertEquals(listOf("Couldn’t send the answer: it asks something else now."), reasons)
        mac.replies = { ok("null") }
        mac.features = emptyList()
        mac.vanish()
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals(emptySet<Feature>(), link.features.value)
        agents.answers(7).deny("ask 1")
        pass()
        assertEquals(Request.Answer(7, "No"), mac.requests.last())
    }

    @Test
    fun `where no agent is, it is looked for when the workspace changes`() = with { link ->
        mac.replies = { if (it is Request.AgentOpen) no("there is no agent in this pane") else ok("null") }
        val session = conversation(link)
        assertEquals(AgentStatus.Unavailable, session.status.value)
        mac.replies = { if (it is Request.AgentOpen) ok("""{"status":{"type":"ready"},"items":[],"ask":null}""") else ok("null") }
        mac.send(Event.Changed(dev.nyx.android.link.Workspace(emptyList())))
        pass()
        assertEquals(AgentStatus.Ready, session.status.value)
    }

    @Test
    fun `repositories are watched while somebody looks`() = with { link ->
        val git = RustGitLink(link.wire)
        pass()
        assertTrue(asked<Request.GitWatch>().isEmpty())
        val screen = CoroutineScope(backgroundScope.coroutineContext + kotlinx.coroutines.Job(backgroundScope.coroutineContext.job))
        screen.launch { git.repos.collect {} }
        screen.launch { git.status("api").collect {} }
        pass()
        assertEquals(listOf(Request.GitWatch(), Request.GitWatch("api")), asked<Request.GitWatch>())
        assertEquals("not known yet, which is not none", null, git.repos.value)
        mac.send(Event.GitRepos(listOf(Repo("api", "api", "~/api", "main"))))
        mac.send(Event.GitChanged("api", Loaded.Ready(GitStatus(emptyList()), readAt = 1)))
        pass()
        assertEquals("api", git.repos.value?.single()?.id)
        assertEquals(Loaded.Ready(GitStatus(emptyList()), readAt = 1), git.status("api").value)
        assertTrue(git.refresh("api").isSuccess)
        assertEquals(Loaded.Ready(GitStatus(emptyList()), readAt = NOW), git.status("api").value)

        mac.replies = { ok("""{"type":"refused","what":"The hook failed.","words":"boom"}""") }
        assertEquals("boom", (git.commit("api", "x").exceptionOrNull() as GitRefused).refusal.words)
        mac.replies = { ok("""{"type":"done","id":"4f2a","summary":"x","files":2}""") }
        assertEquals("4f2a", git.commit("api", "x").getOrThrow().id)

        mac.vanish()
        pass()
        assertEquals(Loaded.Ready(GitStatus(emptyList()), stale = true, readAt = NOW), git.status("api").value)
        screen.cancel()
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals("nobody looks any more", 2, asked<Request.GitWatch>().size)
    }

    @Test
    fun `changes are discarded once or not at all, in the words of the Mac`() = with { link ->
        val git = RustGitLink(link.wire)
        pass()
        mac.replies = { ok("""{"discarded":2,"undo":"1800000000-1a2b3c4d","kept_until":1801209600}""") }
        assertEquals(GitDiscarded(2, "1800000000-1a2b3c4d"), git.discard("r1", listOf("src/a.rs", "new.txt")).getOrThrow())
        assertEquals("""{"t":"git_discard","repo":"r1","paths":["src/a.rs","new.txt"]}""", CoreJson.write(mac.requests.last()))
        mac.replies = { ok("null") }
        assertTrue(git.undoDiscard("r1", "1800000000-1a2b3c4d").isSuccess)
        assertEquals("""{"t":"git_undo_discard","repo":"r1","undo":"1800000000-1a2b3c4d"}""", CoreJson.write(mac.requests.last()))

        val why = "src/a.rs changed after it was discarded, so nothing was put back. What was discarded is kept in ~/Library/Caches/Nyx/discarded/r1"
        mac.replies = { no(why) }
        assertEquals(why, git.undoDiscard("r1", "x").exceptionOrNull()?.message)
        mac.replies = { Answer.Failed(CoreError(CoreError.CLOSED)) }
        assertTrue(git.discard("r1", listOf("a")).exceptionOrNull() is Unheard)
        assertEquals("nor is it known of a commit", true, (git.commit("r1", "Fix").exceptionOrNull() as NotDone).unsure)

        val sent = asked<Request.GitDiscard>().size
        mac.vanish()
        pass()
        val refused = git.discard("r1", listOf("a")).exceptionOrNull()
        assertEquals("The Mac is not connected.", refused?.message)
        mac.addrs = setOf(ScriptedMac.NAME)
        pass(10_000)
        assertEquals("nothing goes later by itself", sent, asked<Request.GitDiscard>().size)
    }

    @Test
    fun `what can be discarded is in the status`() {
        val status = CoreJson.read<GitStatus>(
            kotlinx.serialization.json.Json.parseToJsonElement("""{"files":[{"path":"a","kind":"Modified","staged":false,"added":1,"removed":0,"discard":"restore"},""" +
                """{"path":"b","kind":"Untracked","staged":false,"added":1,"removed":0,"discard":"remove"},{"path":"c","kind":"Renamed","staged":true,"added":0,"removed":0}]}"""),
        )
        assertEquals(listOf(ChangedFile.Discard.Restore, ChangedFile.Discard.Remove, null), status.files.map { it.discard })
    }

    @Test
    fun `the reviews come with who can take a request`() = with { link ->
        val findings = RustFindingsLink(link.wire)
        backgroundScope.launch { findings.reviews.collect {} }
        pass()
        val target = AgentTarget(11, "claude", "In shop")
        mac.send(Event.Findings(Loaded.Ready(emptyList(), readAt = 1), listOf(target)))
        pass()
        assertEquals(listOf(target), findings.agents.value)
        findings.askRepair(listOf("f1"), null, null)
        assertEquals("""{"t":"findings_ask_repair","findings":["f1"],"pane":null,"note":null}""", CoreJson.write(mac.requests.last()))
    }

    @Test
    fun `unpairing leaves nothing of the Mac behind`() = with { link ->
        terminals()
        val pane = RustTerminalLink(link.wire).open(7)
        pass()
        link.unpair()
        pass()
        assertNull(pane.screen.value)
        assertNull(link.features.value)
    }

    private companion object {
        const val NOW = 1_800_000_000L
    }
}
