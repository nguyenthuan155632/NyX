package dev.nyx.android.agent

import android.Manifest
import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasStateDescription
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import androidx.test.espresso.Espresso
import dev.nyx.android.agent.ask.TapGate
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.attach.Attaching
import dev.nyx.android.attach.Source
import dev.nyx.android.attach.Unfit
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.fake.SampleAnswers
import dev.nyx.android.link.fake.SampleCommands
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleSubAgents
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.settle
import dev.nyx.android.screens.show
import dev.nyx.android.voice.ScriptedSpeech
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class AgentPageTest {
    @get:Rule
    val compose = createComposeRule()

    private val sample = SampleConversation
    private val calls = Calls()
    private val speech = ScriptedSpeech("Not yet.")
    private var attaching: Attaching? = null
    private var asked = 0
    private var offered: List<AgentCommand>? = SampleCommands.all
    private val commands = CommandBook { asked++; offered }
    private var shown by mutableStateOf(view(AgentStatus.Loading, emptyList()))

    @Before
    fun allow() = shadowOf(ApplicationProvider.getApplicationContext<Application>()).grantPermissions(Manifest.permission.RECORD_AUDIO)

    private fun open(view: AgentView, millis: Long = 1_000) {
        shown = view
        compose.show(dark = false) { Page(shown, speech, calls, commands = commands, attaching = attaching, newSession = newSession) }
        pause(millis)
    }

    private fun change(view: AgentView) {
        compose.runOnUiThread { shown = view }
        compose.waitForIdle()
        pause(1_000)
    }

    private fun pause(millis: Long = 600) = compose.mainClock.advanceTimeBy(millis)

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        pause()
    }

    private fun tapOn(description: String) {
        compose.onNodeWithContentDescription(description).performClick()
        pause()
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertIsDisplayed()

    private fun misses(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    private val permission = view(AgentStatus.Waiting, sample.tested, sample.permission(SINCE))
    private val risky = view(AgentStatus.Waiting, sample.tested, sample.risky(SINCE))
    private val long = (1..40).map { Message("$it", "Message number $it") }

    @Test
    fun `the tab names the session over it, and the program where the tab has no name`() {
        val resting = view(AgentStatus.Finished, sample.tested)
        assertEquals("api-server", resting.title)
        assertEquals("claude", resting.copy(place = " ").title)
        assertEquals("claude", resting.copy(place = null).title)
        open(resting)
        sees("api-server")
    }

    @Test
    fun `an approval names its ask and is given once`() {
        open(permission)
        tap("Approve once")
        compose.onNodeWithText("Approve once").assertIsNotEnabled()
        compose.onNodeWithText("Deny").assertIsNotEnabled()
        assertEquals(listOf("approve a1"), calls.made)
        pause(TapGate.AGAIN_MS)
        tap("Deny")
        assertEquals(listOf("approve a1", "deny a1"), calls.made)
    }

    @Test
    fun `a reply that did not arrive comes back above what was written meanwhile`() {
        val resting = view(AgentStatus.Finished, sample.tested)
        open(resting)
        compose.onNodeWithContentDescription("Reply").performTextInput("And then this")
        change(view(AgentStatus.Finished, sample.tested, unsent = Unsent("Do that first")))
        sees("Do that first\nAnd then this")
    }

    private val withAgents = long + SampleSubAgents.items(SINCE) + (50..90).map { Message("$it", "Message number $it") }

    /** A sheet moves only with a clock that runs. */
    private fun openTeam(at: Int) {
        compose.mainClock.autoAdvance = true
        compose.onAllNodes(hasClickLabel("show them"))[at].performClick()
        compose.waitForIdle()
    }

    @Test
    fun `the subagents are one tap away at the end of a long conversation, above and below`() {
        open(view(AgentStatus.Working(), withAgents).copy(agentsRunning = 1))
        sees("Message number 90")
        sees("1 agent working")
        compose.onAllNodes(hasClickLabel("show them")).assertCountEquals(2)
        openTeam(1)
        tap("Check the sessions table")
        compose.waitForIdle()
        assertEquals(listOf("open ${SampleSubAgents.DONE}"), calls.made)
    }

    @Test
    fun `from the list of subagents one gets to where one was started`() {
        open(view(AgentStatus.Working(), withAgents).copy(agentsRunning = 1))
        misses("Run the slow tests")
        openTeam(0)
        compose.onNodeWithContentDescription("More about Run the slow tests").performClick()
        compose.onNodeWithText("Jump to where it was started").performClick()
        compose.waitForIdle()
        sees("Run the slow tests")
        sees("3 agents · 1 working · 1 done · 1 failed")
        misses("Message number 90")
        assertEquals(emptyList<String>(), calls.made)
    }

    @Test
    fun `when all are done only the bar at the top leads to them`() {
        val done = withAgents.map { if (it is Step && it.agent != null) it.copy(agent = it.agent.copy(state = SubAgent.State.Done)) else it }
        open(view(AgentStatus.Working(), withAgents).copy(agentsRunning = 1))
        change(view(AgentStatus.Finished, done))
        misses("1 agent working")
        compose.onNodeWithContentDescription("3 agents done").assertIsDisplayed()
        compose.onAllNodes(hasClickLabel("show them")).assertCountEquals(1)
        // The room it took is given back, and the last message is still in view.
        sees("Message number 90")
    }

    @Test
    fun `the bar says the state and the essentials, and its agents are an action of their own`() {
        open(view(AgentStatus.Finished, withAgents, info = SampleConversation.info).copy(agentsRunning = 1))
        sees("Finished")
        sees(" · Opus 5.6")
        misses(" · $0.32")
        compose.onNodeWithContentDescription("1 agent working").assertIsDisplayed()
        compose.onNodeWithContentDescription("Look at what it works on").assertIsDisplayed()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Finished").performClick()
        compose.waitForIdle()
        sees("$0.32")
    }

    @Test
    @Config(qualifiers = "w340dp-h700dp-xhdpi")
    fun `on a narrow phone the actions go behind the dots before the switch is squeezed`() {
        open(view(AgentStatus.Finished, withAgents, info = SampleConversation.info).copy(agentsRunning = 1))
        sees("Finished")
        compose.onNodeWithContentDescription("Terminal").assertIsDisplayed()
        compose.onNodeWithContentDescription("Look at what it works on").assertDoesNotExist()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithContentDescription("1 agent working").performClick()
        compose.waitForIdle()
        sees("Look at what it works on")
    }

    @Test
    fun `items that the Mac says twice do not end the app`() {
        val twice = SampleSubAgents.items(SINCE).let { it + Message("m", "Hm") + it }
        open(view(AgentStatus.Working(), twice).copy(agentsRunning = 1))
        openTeam(0)
        compose.onNodeWithContentDescription("More about Read the cart").assertIsDisplayed()
    }

    @Test
    fun `nothing is said to work while the Mac is not reached`() {
        open(view(AgentStatus.ReadOnly(AgentStatus.Working()), withAgents).copy(agentsRunning = 1))
        misses("1 agent working")
        compose.onNodeWithContentDescription("3 agents").assertIsDisplayed()
    }

    private fun type(text: String) {
        compose.onNodeWithContentDescription("Reply").performTextReplacement(text)
        pause()
    }

    private fun holds(text: String) = compose.onNodeWithContentDescription("Reply").assertTextEquals(text)

    @Test
    fun `a slash offers the commands, and the one that is taken is ready for the rest`() {
        open(view(AgentStatus.Finished))
        assertEquals("nobody typed one", 0, asked)
        type("/")
        sees("/changelog")
        compose.onNodeWithContentDescription("Send").assertIsNotEnabled()
        type("/com")
        misses("/changelog")
        sees("[instructions]")
        tap("/compact")
        holds("/compact ")
        misses("[instructions]")
        compose.onNodeWithContentDescription("Reply").performTextInput("keep the plan")
        pause()
        holds("/compact keep the plan")
        tapOn("Send")
        assertEquals(listOf("reply /compact keep the plan"), calls.made)
        assertEquals("asked once", 1, asked)
    }

    @Test
    fun `a dollar offers the skills of Codex in the same way`() {
        offered = SampleCommands.codex
        open(view(AgentStatus.Finished))
        type("$")
        sees("\$tidy-up")
        misses("/compact")
        compose.onNodeWithContentDescription("Send").assertIsNotEnabled()
        type("\$ti")
        misses("\$release-notes")
        tap("\$tidy-up")
        holds("\$tidy-up")
        pause(1_000)
        tapOn("Send")
        type("$5 is the price")
        tapOn("Send")
        assertEquals(listOf("reply \$tidy-up", "reply $5 is the price"), calls.made)
        assertEquals("asked once", 1, asked)
    }

    @Test
    fun `what was taken or put away is not offered again after the phone is turned`() {
        offered = SampleCommands.codex
        val turning = StateRestorationTester(compose)
        shown = view(AgentStatus.Finished)
        compose.mainClock.autoAdvance = false
        turning.setContent { NyxTheme(NyxPalette.of(false)) { Page(shown, speech, calls, commands = commands) } }
        pause(1_000)
        fun staysAway(text: String) {
            compose.onNodeWithTag("commands").assertDoesNotExist()
            // The page has to go before it comes back, which takes a frame.
            compose.mainClock.autoAdvance = true
            turning.emulateSavedInstanceStateRestore()
            compose.mainClock.autoAdvance = false
            pause(1_000)
            holds(text)
            compose.onNodeWithTag("commands").assertDoesNotExist()
        }
        type("\$ti")
        tap("\$tidy-up")
        staysAway("\$tidy-up")
        type("/")
        Espresso.pressBack()
        pause()
        staysAway("/")
        type("/m")
        sees("/model")
    }

    @Test
    fun `to an agent without skills a dollar is a text`() {
        open(view(AgentStatus.Finished))
        type("$")
        compose.onNodeWithTag("commands").assertDoesNotExist()
        tapOn("Send")
        assertEquals(listOf("reply $"), calls.made)
    }

    @Test
    fun `a part of a name is completed instead of sent, also by a double tap`() {
        open(view(AgentStatus.Finished))
        type("/cl")
        compose.onNodeWithContentDescription("Send").assertDoesNotExist()
        compose.onNodeWithContentDescription("Take /clear").performClick()
        compose.mainClock.advanceTimeBy(100)
        holds("/clear ")
        compose.onNodeWithContentDescription("Send").performClick()
        pause(1_000)
        assertEquals(emptyList<String>(), calls.made)
        tapOn("Send")
        assertEquals(listOf("reply /clear"), calls.made)
    }

    @Test
    fun `the key of the keyboard sends no part of a name either`() {
        open(view(AgentStatus.Finished))
        type("/cl")
        compose.onNodeWithContentDescription("Reply").performImeAction()
        pause()
        assertEquals(emptyList<String>(), calls.made)
        holds("/clear ")
    }

    @Test
    fun `a menu is chosen from in the terminal`() {
        open(view(AgentStatus.Finished))
        type("/mod")
        tap("/model")
        type("/model")
        tapOn("Send")
        type("/model opus")
        tapOn("Send")
        assertEquals(listOf("reply /model, then to the terminal", "reply /model opus"), calls.made)
    }

    @Test
    fun `an answer and a command for a menu are kept until word of them comes back`() {
        val out = attaching().also { attaching = it }.outgoing
        fun kept() = out.echoes.kept().map { it.text }
        open(view(AgentStatus.Finished))
        type("/model")
        tapOn("Send")
        assertEquals(listOf("/model"), kept())
        compose.runOnUiThread { calls.sent!!.done() }
        assertEquals(emptyList<String>(), kept())

        change(permission)
        tap("Reply with something else")
        type("rather not")
        tapOn("Send")
        assertEquals(listOf("reply /model, then to the terminal", "reply rather not"), calls.made)
        assertEquals(listOf("rather not"), kept())
        misses("rather not")
        compose.runOnUiThread { calls.sent!!.failed(Unsent("rather not")) }
        assertEquals(emptyList<String>(), kept())
        assertEquals("rather not", out.draft.text)
    }

    @Test
    fun `while the agent asks, a text with a slash is the answer`() {
        open(permission)
        tap("Reply with something else")
        compose.onNodeWithContentDescription("Commands").assertDoesNotExist()
        type("/cl")
        misses("/clear")
        tapOn("Send")
        assertEquals(listOf("reply /cl"), calls.made)
        assertEquals(0, asked)
    }

    @Test
    fun `a Mac without commands takes the text as it is`() {
        offered = emptyList()
        open(view(AgentStatus.Finished))
        tapOn("Commands")
        holds("/")
        type("/cl")
        tapOn("Send")
        assertEquals(listOf("reply /cl"), calls.made)
        compose.onNodeWithContentDescription("Commands").assertDoesNotExist()
    }

    @Test
    fun `the button shows all of them, and Back puts them away`() {
        open(view(AgentStatus.Finished))
        tapOn("Commands")
        holds("/")
        compose.onNodeWithTag("commands").assertIsDisplayed()
        Espresso.pressBack()
        pause()
        compose.onNodeWithTag("commands").assertDoesNotExist()
        type("/u")
        sees("/usage")
    }

    @Test
    fun `the pane of a conversation was closed`() {
        open(view(AgentStatus.Stopped(), sample.tested).copy(closed = true))
        sees("The pane of claude was closed. You can still read what was said.")
        sees("Closed")
        misses("claude stopped by itself")
        misses("Start again")
        misses("See terminal")
        for (way in listOf("Look at what it works on", "Terminal")) compose.onNodeWithContentDescription(way).assertDoesNotExist()
        change(permission.copy(closed = true))
        misses("Approve once")
    }

    @Test
    fun `a panel that has just risen takes no tap`() {
        open(permission, millis = 100)
        compose.onNodeWithText("Approve once").performClick()
        pause()
        assertEquals(emptyList<String>(), calls.made)
    }

    @Test
    fun `something risky is asked twice, and a double tap approves nothing`() {
        open(risky)
        sees("This can’t be undone.")
        val approve = compose.onNodeWithText("Approve once").fetchSemanticsNode().boundsInRoot.center
        tap("Approve once")
        assertEquals(emptyList<String>(), calls.made)
        compose.onAllNodes(isRoot()).onLast().performTouchInput { down(approve); up() }
        pause()
        sees("This can’t be undone.")
        assertEquals(emptyList<String>(), calls.made)
        tap("Approve once")
        tap("Yes, approve once")
        assertEquals(listOf("approve a2"), calls.made)
    }

    @Test
    fun `a reply in place of an answer stays open when the ask is read again`() {
        open(permission)
        tap("Reply with something else")
        change(view(AgentStatus.Loading, sample.tested))
        change(permission)
        misses("Approve once")
        sees("Back to the answers")
        change(risky)
        sees("Approve once")
    }

    @Test
    @Config(qualifiers = "w1200dp-h800dp")
    fun `a reply stays open when the page gets room for the terminal`() {
        var width by mutableStateOf(500.dp)
        shown = permission
        compose.show(dark = false) { Box(Modifier.width(width)) { Page(shown, speech, calls, terminal = { TerminalStandIn() }) } }
        pause(1_000)
        tap("Reply with something else")
        compose.runOnUiThread { width = 1100.dp }
        compose.waitForIdle()
        pause(1_000)
        sees("> the terminal")
        sees("Back to the answers")
        misses("Approve once")
    }

    @Test
    fun `a new ask starts from its own question`() {
        open(risky)
        tap("Approve once")
        change(permission)
        misses("Yes, approve once")
        sees("Run the database migration on staging?")
    }

    @Test
    fun `an option is chosen by its place`() {
        open(view(AgentStatus.Waiting, ask = sample.choice(SINCE)))
        tap("Ask them to sign in")
        assertEquals(listOf("choose a3 1"), calls.made)
    }

    @Test
    fun `the row that leads from the answers to the field is a tap in it`() {
        open(permission)
        tap("Reply with something else")
        field().assertIsFocused()
        tap("Back to the answers")
        change(risky)
        change(view(AgentStatus.Finished, sample.tested))
        field().assertIsNotFocused()
    }

    /** Else Android gives the next key to what is first on the page, and a space leaves it. */
    private fun keepsKeys() = assertTrue((compose.onAllNodes(isRoot())[0].fetchSemanticsNode().root as ViewRootForTest).view.hasFocus())

    @Test
    fun `what is typed on after the field has gone does nothing on the page`() {
        open(view(AgentStatus.Working("Editing"), sample.tested))
        field().performClick()
        field().performTextInput("Back up fi")
        keepsKeys()
        change(permission)
        misses("Reply")
        keepsKeys()
        compose.onAllNodes(isRoot())[0].performKeyInput { pressKey(Key.Enter); pressKey(Key.Spacebar); pressKey(Key.Enter) }
        pause()
        assertEquals(emptyList<String>(), calls.made)
        change(view(AgentStatus.Finished, sample.tested))
        field().assertIsNotFocused()
        field().performClick()
        field().assertIsFocused()
        tapOn("Send")
        field().assertIsNotFocused()
        keepsKeys()
    }

    @Test
    fun `what is typed on after the connection was lost does nothing on the page`() {
        open(view(AgentStatus.Working("Editing"), sample.tested))
        field().performClick()
        field().performTextInput("Back up fi")
        pause()
        change(view(AgentStatus.ReadOnly(AgentStatus.Working("Editing")), sample.tested))
        keepsKeys()
        compose.onAllNodes(isRoot())[0].performKeyInput { pressKey(Key.Enter); pressKey(Key.Spacebar); pressKey(Key.Enter) }
        pause()
        assertEquals(emptyList<String>(), calls.made)
    }

    @Test
    fun `a reply can be written in place of an answer`() {
        open(permission)
        tap("Reply with something else")
        misses("Approve once")
        compose.onNodeWithContentDescription("Reply").performTextInput(" Back up first ")
        pause()
        tapOn("Send")
        assertEquals(listOf("reply Back up first"), calls.made)
        tap("Back to the answers")
        sees("Approve once")
    }

    private fun field() = compose.onNodeWithContentDescription("Reply")

    private fun typing(words: String) {
        field().performClick()
        field().assertIsFocused()
        field().performTextInput(words)
        pause()
    }

    @Test
    fun `sending a reply leaves the field, by either button`() {
        open(view(AgentStatus.Finished))
        typing("Go on")
        tapOn("Send")
        field().assertIsNotFocused()
        typing("And then")
        field().performImeAction()
        pause()
        field().assertIsNotFocused()
        assertEquals(listOf("reply Go on", "reply And then"), calls.made)
    }

    @Test
    fun `two quick taps on Send send once, and nothing empty`() {
        open(view(AgentStatus.Finished))
        typing("Go on")
        repeat(2) { compose.onNodeWithContentDescription("Send").performClick() }
        pause()
        assertEquals(listOf("reply Go on"), calls.made)
    }

    @Test
    fun `an empty reply is not sent and the field is kept`() {
        open(view(AgentStatus.Finished))
        typing(" ")
        field().performImeAction()
        pause()
        field().assertIsFocused()
        assertEquals(emptyList<String>(), calls.made)
    }

    @Test
    fun `dragging the conversation leaves the field and keeps what was typed`() {
        open(view(AgentStatus.Finished, long))
        typing("Not sent yet")
        compose.onAllNodes(isRoot()).onLast().performTouchInput { swipeDown(startY = centerY, endY = bottom * 0.7f) }
        pause()
        field().assertIsNotFocused()
        sees("Not sent yet")
    }

    @Test
    fun `new content does not take the person to the field or out of it`() {
        open(view(AgentStatus.Finished, long))
        change(shown.copy(items = long + Message("41", "Message number 41")))
        field().assertIsNotFocused()
        typing("Meanwhile")
        change(shown.copy(items = shown.items + Message("42", "Message number 42")))
        field().assertIsFocused()
        sees("Message number 42")
    }

    @Test
    fun `only a tap in the field, or on the row that leads to it, starts the typing`() {
        open(permission)
        field().assertDoesNotExist()
        tap("Reply with something else")
        field().assertIsFocused()
        typing("Back up first")
        tap("Back to the answers")
        tap("Approve once")
        change(view(AgentStatus.Finished, sample.tested))
        field().assertIsNotFocused()
        typing("Speak")
        tapOn("Speak")
        tap("Stop")
        field().assertIsNotFocused()
    }

    @Test
    fun `a spoken reply lands in the field and is sent only by hand`() {
        open(view(AgentStatus.Finished))
        // A sheet needs its window laid out before it slides in.
        compose.mainClock.autoAdvance = true
        tapOn("Speak")
        sees("Not yet.")
        tap("Cancel")
        assertEquals(false, speech.state.value.isOpen)
        misses("Not yet.")
        typing("No.")
        tapOn("Speak")
        tap("Stop")
        assertEquals(false, speech.state.value.isOpen)
        sees("No. Not yet.")
        assertEquals(emptyList<String>(), calls.made)
        tapOn("Send")
        assertEquals(listOf("reply No. Not yet."), calls.made)
    }

    @Test
    fun `without the link nothing can be answered`() {
        open(permission.copy(status = AgentStatus.ReadOnly(AgentStatus.Waiting)))
        sees("Mac offline. Answers can’t be sent now.")
        compose.onNodeWithText("Approve once").assertIsNotEnabled()
        sees("That was before the connection was lost. Your Mac knows what happened since.")
        tap("Retry")
        assertEquals(listOf("retry"), calls.made)
    }

    @Test
    fun `a stopped agent can be started again`() {
        open(view(AgentStatus.Stopped(sample.STOPPED)))
        tap("Start again")
        tap("See terminal")
        assertEquals(listOf("restart", "terminal"), calls.made)
    }

    @Test
    fun `opening a step asks for its detail`() {
        open(view(AgentStatus.Finished))
        misses("Edited session.ts")
        tap("Read 3 files, edited 2")
        tap("Edited session.ts")
        compose.settle()
        sees("Reading…")
        assertEquals(listOf("detail s3"), calls.made)
        change(shown.copy(items = shown.items.map { if (it is AgentItem.Step) it.copy(detail = sample.detail(it)) else it }))
        misses("Reading…")
    }

    @Test
    fun `the end is in view when long prompts get their buttons after it was reached`() {
        val prompts = List(4) { Prompt("p$it", "Read this line and the next one, please.\n".repeat(20)) }
        open(view(AgentStatus.Loading, emptyList()))
        change(view(AgentStatus.Finished, prompts + Message("end", "The very end")))
        val end = compose.onNodeWithText("The very end").fetchSemanticsNode().boundsInRoot
        val field = compose.onNodeWithContentDescription("Reply").fetchSemanticsNode().boundsInRoot
        assertTrue("$end is under $field", end.bottom < field.top)
    }

    @Test
    fun `the end is followed until the person scrolls away`() {
        open(view(AgentStatus.Finished, long))
        sees("Message number 40")
        change(shown.copy(items = long + Message("41", "Message number 41")))
        sees("Message number 41")
        compose.onNodeWithContentDescription("Go to the latest").assertDoesNotExist()

        compose.onAllNodes(isRoot()).onLast().performTouchInput { swipeDown(startY = centerY, endY = bottom * 0.8f) }
        pause(2_000)
        misses("Message number 41")
        compose.onNodeWithContentDescription("Go to the latest").assertIsDisplayed()
        change(shown.copy(items = shown.items + Message("42", "Message number 42")))
        misses("Message number 42")
        tapOn("New messages")
        pause(2_000)
        sees("Message number 42")
        compose.onNodeWithContentDescription("New messages").assertDoesNotExist()
    }

    @Test
    fun `what the person says brings the end back, and what others say does not`() {
        attaching = attaching()
        val items = listOf(AgentItem.Prompt("0", "Begin")) + long
        open(view(AgentStatus.Finished, items))
        compose.onAllNodes(isRoot()).onLast().performTouchInput { swipeDown(startY = centerY, endY = bottom * 0.8f) }
        pause(2_000)
        misses("Message number 40")
        change(shown.copy(items = items + AgentItem.Prompt("41", "Typed at the Mac")))
        pause(2_000)
        misses("Typed at the Mac")
        typing("Go on")
        tapOn("Send")
        pause(2_000)
        sees("Go on")
        compose.onAllNodes(isRoot()).onLast().performTouchInput { swipeDown(startY = centerY, endY = bottom * 0.8f) }
        pause(2_000)
        misses("Typed at the Mac")
        compose.runOnUiThread { calls.sent!!.failed(Unsent("Go on", null)) }
        compose.waitForIdle()
        pause(2_000)
        misses("Typed at the Mac")
        holds("Go on")
    }

    @Test
    fun `what was just sent does not stand alone where the conversation is being read again`() {
        attaching = attaching()
        attaching!!.outgoing.echoes.add("Go on")
        open(view(AgentStatus.Loading, emptyList()))
        prompts.assertCountEquals(0)
        change(view(AgentStatus.Working(), long))
        sees("Go on")
    }

    @Test
    fun `to an agent that was asked nothing yet it is the first`() {
        attaching = attaching()
        attaching!!.outgoing.echoes.add("Go on")
        open(view(AgentStatus.Ready, emptyList()))
        sees("Go on")
    }

    private val prompts get() = compose.onAllNodesWithText("Go on")

    private var newSession by mutableStateOf<NewSession?>(null)
    private val info = AgentInfo("Fable 5.2", "high", mode = "bypass permissions", cwd = "~/work/nyx")

    private fun offersSession() {
        newSession = NewSession(starting = false) { calls.made += "new session" }
    }

    @Test
    fun `a new session starts with one tap, also while the agent works`() {
        attaching = attaching()
        offersSession()
        open(view(AgentStatus.Working(), long, info = info))
        tapOn("Add")
        compose.settle()
        sees("Photo library")
        val row = compose.onNodeWithText("New session")
        row.assert(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button))
        row.assertTextEquals("New session", sessionLike(info, null, phoneWords()))
        // A second tap finds the sheet on its way out.
        compose.mainClock.autoAdvance = false
        row.performClick()
        row.performClick()
        compose.settle()
        compose.mainClock.autoAdvance = true
        assertEquals(listOf("new session"), calls.made)
        misses("Photo library")
    }

    @Test
    fun `one that is starting says so, and no other can be started`() {
        attaching = attaching()
        offersSession()
        open(view(AgentStatus.Finished, long, info = info))
        compose.runOnUiThread { newSession = NewSession(starting = true) { calls.made += "new session" } }
        compose.settle()
        sees("Starting a new session…")
        tapOn("Add")
        compose.settle()
        compose.onNodeWithText("New session").assertTextEquals("New session", "Starting a new session…").assertIsNotEnabled().assertHasNoClickAction()
        assertEquals(emptyList<String>(), calls.made)
    }

    @Test
    fun `while the agent asks, the field that takes the place of the answers has it too`() {
        attaching = attaching()
        offersSession()
        open(permission)
        tap("Reply with something else")
        tapOn("Add")
        compose.settle()
        tap("New session")
        compose.settle()
        assertEquals(listOf("new session"), calls.made)
    }

    @Test
    fun `a Mac that takes no pictures can still start a session`() {
        attaching = attaching(takes = false)
        offersSession()
        open(view(AgentStatus.Finished, long))
        tapOn("Add")
        compose.settle()
        sees("New session")
        sees("In api-server")
        misses("Photo library")
    }

    @Test
    fun `a Mac that cannot start one offers only pictures`() {
        attaching = attaching()
        open(view(AgentStatus.Finished, long, info = info))
        tapOn("Add from the phone")
        compose.settle()
        sees("Add a picture")
        sees("Photo library")
        misses("New session")
    }

    @Test
    fun `what is sent is there at once, and the prompt of the Mac takes its place`() {
        attaching = attaching()
        open(view(AgentStatus.Working(), long))
        typing("Go on")
        tapOn("Send")
        prompts.assertCountEquals(1)
        sees("Go on")
        compose.onNodeWithText("Go on").assert(hasStateDescription("Sending"))
        val place = compose.onNodeWithText("Go on").getBoundsInRoot()
        compose.runOnUiThread { calls.sent!!.done() }
        pause()
        compose.onNodeWithText("Go on").assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.StateDescription))
        // In no frame there are two of them or none.
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { shown = shown.copy(items = long + AgentItem.Prompt("41", "Go on", queued = false)) }
        repeat(20) {
            compose.mainClock.advanceTimeByFrame()
            prompts.assertCountEquals(1)
            assertEquals(place, compose.onNodeWithText("Go on").getBoundsInRoot())
        }
    }

    @Test
    fun `what may not have been sent says so where it stands, and only a tap puts it back`() {
        attaching = attaching()
        open(view(AgentStatus.Finished, long))
        typing("Go on")
        tapOn("Send")
        compose.runOnUiThread { calls.sent!!.failed(Unsent("Go on", "Couldn’t send the reply: the connection was lost.")) }
        compose.waitForIdle()
        pause(2_000)
        sees("May not have been sent")
        sees("Reply to claude")
        tap("Put it back in the field")
        misses("May not have been sent")
        holds("Go on")
        assertEquals(listOf("reply Go on"), calls.made)
    }

    @Test
    fun `what another app shared is in view although the agent asks something`() {
        attaching = attaching()
        attaching!!.outgoing.bring(listOf(Source { throw Unfit("Nothing in it.") }))
        open(view(AgentStatus.Loading, emptyList()))
        change(permission)
        pause(1_000)
        sees("Nothing in it.")
        misses("Approve once")
        tap("Back to the answers")
        sees("Approve once")
    }

    @Test
    fun `an answer in the field is not shown before the agent has it`() {
        attaching = attaching()
        open(permission)
        tap("Reply with something else")
        typing("Go on")
        tapOn("Send")
        prompts.assertCountEquals(0)
        assertEquals(listOf("reply Go on"), calls.made)
    }

    @Test
    fun `the bar over the field is there while the row of the subagents is not in view`() {
        open(view(AgentStatus.Working(), SampleSubAgents.items(SINCE)).copy(agentsRunning = 1))
        sees("3 agents · 1 working · 1 done · 1 failed")
        misses("1 agent working")
        change(view(AgentStatus.Working(), SampleSubAgents.items(SINCE) + long).copy(agentsRunning = 1))
        sees("1 agent working")
        sees("Message number 40")
        // Those that another subagent started have no row here.
        change(view(AgentStatus.Working(), long).copy(agentsRunning = 1))
        sees("1 agent working")
    }

    @Test
    fun `the panel with the answers does not hide the end`() {
        open(view(AgentStatus.Working("Thinking"), long))
        change(view(AgentStatus.Waiting, long, sample.permission(SINCE)))
        sees("Message number 40")
    }

    @Test
    fun `a failed step makes its line say so, and what goes on is below`() {
        open(view(AgentStatus.Working("Running pnpm test auth"), sample.working.dropLast(1)))
        sees("Read 3 files, edited 2, ran 1 command · 1 failed")
        sees("Running pnpm test auth…")
        change(view(AgentStatus.Working(), sample.working))
        sees("Thinking…")
    }

    @Test
    fun `a long prompt is folded`() {
        val text = (1..20).joinToString("\n") { "Line $it" }
        open(view(AgentStatus.Finished, listOf(AgentItem.Prompt("1", text))))
        tap("Show more")
        tap("Show less")
        sees("Show more")
    }

    @Test
    fun `holding a message offers to copy it`() {
        open(view(AgentStatus.Finished, long.take(1)))
        compose.onNodeWithText("Message number 1").performTouchInput { longClick() }
        compose.settle()
        sees("Select text")
        tap("Copy")
        compose.settle()
        misses("Select text")
    }

    @Test
    fun `a picture opens over the page, among all the others`() {
        open(view(AgentStatus.Finished, SampleAnswers.pictures()))
        compose.onNodeWithContentDescription("Sign in, laptop, and 2 more pictures").assertIsDisplayed()
        tapOn("Sign in, small phone")
        sees("3 of 7")
        compose.onAllNodes(isRoot()).onLast().performTouchInput { swipeLeft() }
        pause(1_500)
        sees("4 of 7")
        tapOn("Close")
        misses("4 of 7")
    }
}
