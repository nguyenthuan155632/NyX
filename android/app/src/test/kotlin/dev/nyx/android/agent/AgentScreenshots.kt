package dev.nyx.android.agent

import androidx.compose.foundation.layout.Column
import dev.nyx.android.attach.Echo
import dev.nyx.android.link.AgentInfo
import androidx.compose.runtime.Composable
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import dev.nyx.android.agent.ask.TapGate
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.agent.pictures.NoPictures
import dev.nyx.android.agent.sub.SubAgentActions
import dev.nyx.android.agent.sub.SubAgentPage
import androidx.compose.foundation.background
import androidx.compose.ui.Modifier
import dev.nyx.android.agent.sub.TeamCount
import dev.nyx.android.design.Nyx
import dev.nyx.android.agent.sub.SubAgentView
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.fake.SampleAnswers
import dev.nyx.android.link.fake.SampleCommands
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.fake.SampleSubAgents
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.TABLET
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.settle
import dev.nyx.android.screens.show
import dev.nyx.android.words.rememberWords
import dev.nyx.android.voice.ScriptedSpeech
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val FOLDABLE = "w904dp-h840dp-xhdpi"

/** The pictures carry the names of the files in design/android. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class AgentScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val sample = SampleConversation
    private val permission = view(AgentStatus.Waiting, sample.tested, sample.permission(SINCE))
    private val risky = view(AgentStatus.Waiting, sample.tested, sample.risky(SINCE), name = "codex")
    private val choice = view(AgentStatus.Waiting, sample.edits, sample.choice(SINCE))

    private fun picture(
        name: String,
        fontScale: Float = 1f,
        taps: List<String> = emptyList(),
        content: @Composable () -> Unit,
    ) {
        compose.show(dark = theme == "dark", fontScale, content = content)
        pause(TapGate.RISE_MS + 100)
        for (tap in taps) {
            if (tap == "Speak") compose.onNodeWithContentDescription(tap).performClick()
            else compose.onNodeWithText(tap).performClick()
            compose.settle()
        }
        capture("$name-$theme")
    }

    private fun pause(millis: Long) = compose.mainClock.advanceTimeBy(millis)

    @Test
    fun working() = picture("agent-working") {
        Page(view(AgentStatus.Working("Editing timeout.test.ts"), sample.working))
    }

    @Test
    fun asksPermission() = picture("agent-asks-permission") { Page(permission) }

    @Test
    fun aDialogIsOpen() = picture("agent-dialog-open") { Page(view(AgentStatus.Waiting, sample.edits).copy(dialog = true)) }

    @Test
    fun asksToChoose() = picture("agent-asks-you-to-choose") { Page(choice) }

    @Test
    fun asksForSomethingRisky() = picture("agent-asks-risky") { Page(risky) }

    @Test
    fun confirmsSomethingRisky() =
        picture("agent-asks-risky-again", taps = listOf("Approve once")) { Page(risky) }

    @Test
    fun replyByVoice() = picture(
        "agent-reply-by-voice",
        taps = listOf("Reply with something else", "Speak"),
    ) { Page(permission, ScriptedSpeech("Not yet. Back up the staging database first, then ask me again.")) }

    @Test
    fun replyInWords() = picture("agent-reply-in-words", taps = listOf("Reply with something else")) { Page(permission) }

    private fun typed(name: String, text: String, fontScale: Float = 1f, take: String? = null, toCodex: Boolean = false) {
        compose.show(dark = theme == "dark", fontScale, keyboard = 300) {
            val agent = if (toCodex) "codex" else "claude"
            Page(view(AgentStatus.Finished, sample.finished, name = agent), commands = CommandBook { if (toCodex) SampleCommands.codex else SampleCommands.all })
        }
        pause(TapGate.RISE_MS + 100)
        compose.onNodeWithContentDescription("Reply").performTextReplacement(text)
        compose.settle()
        take?.let { compose.onNodeWithText(it).performClick(); compose.settle() }
        capture("$name-$theme")
    }

    @Test
    fun commands() = typed("agent-commands", "/")

    @Test
    fun commandsLike() = typed("agent-commands-like", "/co")

    @Test
    fun skills() = typed("agent-skills", "$", toCodex = true)

    @Test
    fun skillsLike() = typed("agent-skills-like", "\$ti", toCodex = true)

    @Test
    fun commandsLargeFont() = typed("agent-commands-large-font", "/", fontScale = 2f)

    @Test
    fun commandTaken() = typed("agent-command-taken", "/comp", take = "/compact")

    @Test
    fun commandsButton() = picture("agent-commands-button") {
        Page(view(AgentStatus.Finished, sample.finished), commands = CommandBook { SampleCommands.all })
    }

    @Test
    fun finished() = picture("agent-finished") { Page(view(AgentStatus.Finished, sample.finished)) }

    @Test
    fun thoughtUnfolded() = picture("agent-thought-unfolded", taps = listOf("Thought for 10s, ran pnpm test auth")) {
        Page(view(AgentStatus.Finished, sample.finished))
    }

    @Test
    fun notices() = picture("agent-notices") { Page(view(AgentStatus.Finished, sample.noticed)) }

    @Test
    fun noticesLargeFont() = picture("agent-notices-large-font", fontScale = 2f) { Page(view(AgentStatus.Finished, sample.noticed)) }

    @Test
    fun noticeOpened() = picture("agent-notice-opened", taps = listOf("Recap")) { Page(view(AgentStatus.Finished, sample.finished)) }

    @Test
    fun stepsUnfolded() = picture("agent-steps-unfolded", taps = listOf("Read 3 files, edited 2, ran 1 command · 1 failed")) {
        Page(view(AgentStatus.Working("Running pnpm test auth"), sample.working))
    }

    @Test
    fun stepsUnfoldedLargeFont() = picture("agent-steps-unfolded-large-font", fontScale = 2f, taps = listOf("Read 3 files, edited 2, ran 1 command · 1 failed")) {
        Page(view(AgentStatus.Working("Running pnpm test auth"), sample.working))
    }

    @Test
    fun stepOpened() {
        val opened = sample.working.map { if (it is Step) it.copy(detail = sample.detail(it)) else it }
        picture("agent-step-opened", taps = listOf("Read 3 files, edited 2, ran 1 command · 1 failed", "Edited timeout.ts")) {
            Page(view(AgentStatus.Finished, opened))
        }
    }

    @Test
    fun longAnswer() {
        picture("agent-long-answer-end") { Page(view(AgentStatus.Finished, SampleAnswers.long())) }
        compose.onAllNodes(hasScrollToIndexAction()).onFirst().performScrollToIndex(0)
        pause(600)
        capture("agent-long-answer-$theme")
    }

    /** Nothing of the conversation is seen between the field and the keyboard, or cut in the middle under the bar. */
    @Test
    fun awayFromTheEndWithTheKeyboard() = scrolledBack("agent-scrolled-back-keyboard", keyboard = 320)

    @Test
    fun awayFromTheEnd() = scrolledBack("agent-scrolled-back", keyboard = 0)

    private fun scrolledBack(name: String, keyboard: Int) {
        compose.show(dark = theme == "dark", keyboard = keyboard) { Page(view(AgentStatus.Finished, SampleAnswers.long())) }
        pause(600)
        compose.onAllNodes(hasScrollToIndexAction()).onFirst().performTouchInput { swipeDown(top, bottom * 0.6f, 600) }
        pause(2_000)
        compose.onNodeWithContentDescription("Go to the latest").assertIsDisplayed()
        capture("$name-$theme")
    }

    @Test
    fun pictures() = picture("agent-pictures") { Page(view(AgentStatus.Finished, SampleAnswers.pictures())) }

    @Test
    fun viewer() {
        compose.show(dark = theme == "dark") { Page(view(AgentStatus.Finished, SampleAnswers.pictures())) }
        pause(600)
        compose.onNodeWithContentDescription("Sign in, small phone").performClick()
        pause(600)
        capture("agent-picture-viewer-$theme")
    }

    @Test
    fun picturesOnTheirWay() = picture("agent-pictures-loading") {
        Page(view(AgentStatus.Finished, SampleAnswers.pictures()), pictures = NoPictures)
    }

    @Test
    fun pointedAt() = picture("agent-pointed-at") { Page(view(AgentStatus.Finished, SampleAnswers.pointed())) }

    @Test
    fun pointedAtOpened() = picture("agent-pointed-at-opened", taps = listOf("1 failed, 12 passed")) {
        Page(view(AgentStatus.Finished, SampleAnswers.pointed()))
    }

    @Test
    fun pointedAtLarge() = picture("agent-pointed-at-large-font", fontScale = 2f) {
        Page(view(AgentStatus.Finished, SampleAnswers.pointed()))
    }

    /** Beside the bar without one, which is as tall. */
    @Test
    fun info() = picture("agent-info") {
        Page(view(AgentStatus.Working("Editing timeout.test.ts"), sample.working, info = sample.info))
    }

    @Test
    fun infoOpened() = picture("agent-info-opened", taps = listOf("Finished")) {
        Page(view(AgentStatus.Finished, sample.finished, info = sample.info))
    }

    /** Nothing said yet, and the field has the caret: all of the three lines and of the hint is there. */
    private fun begun(name: String, fontScale: Float = 1f) {
        compose.show(dark = theme == "dark", fontScale, keyboard = 300) {
            Page(view(AgentStatus.Ready, emptyList(), info = AgentInfo(model = "Fable 5.2", cost = "\$0.00")), attaching = attaching(), commands = CommandBook { SampleCommands.all })
        }
        pause(TapGate.RISE_MS + 100)
        compose.onNodeWithContentDescription("Reply").performClick()
        compose.settle()
        capture("$name-$theme")
    }

    @Test
    fun begun() = begun("agent-begun")

    @Test
    fun begunMedium() = begun("agent-begun-medium-font", fontScale = 1.3f)

    @Test
    fun begunLarge() = begun("agent-begun-large-font", fontScale = 2f)

    /** Commands of the shell and of the agent itself, with what they printed. */
    @Test
    fun shell() = picture("agent-shell") {
        val items = listOf(
            AgentItem.Prompt("1", "! ls -a"), AgentItem.Message("2", "```\n.\n..\n.git\nCargo.toml\nREADME.md\nsrc\n```"),
            AgentItem.Prompt("3", "! git status --short"), AgentItem.Message("4", "M src/auth/session.ts"),
            AgentItem.Prompt("5", "/compact keep the names"), AgentItem.Message("6", "Compacted."),
            AgentItem.Prompt("7", "! pnpm test auth", queued = true),
        )
        Page(view(AgentStatus.Working("Reading"), items))
    }

    /** One was told something more while it works. */
    @Test
    fun subAgentTold() = picture("agent-subagent-told") {
        val said = sub(SampleSubAgents.RUNNING)
        SubPage(said.copy(items = said.items + AgentItem.Prompt("t1", "Look at the guest cart too.") + AgentItem.Prompt("t2", "And say in which unit.", queued = true)))
    }

    /** What was sent from here, from its first moment on, and one that waits at the Mac. */
    @Test
    fun echoes() {
        val attaching = attaching()
        val said = attaching.outgoing.echoes
        said.add("And why did nobody see it?").let { said.change(it, Echo.State.Sent) }
        said.add("Then look at the other branch.").let { said.change(it, Echo.State.Unsure("Couldn’t send the reply: the connection was lost.")) }
        said.add("Also run the linter.")
        val queued = AgentItem.Prompt("q", "Look at the tablet too.", queued = true)
        said.tell(sample.working + queued, emptyMap())
        picture("agent-echoes") { Page(view(AgentStatus.Working("Editing timeout.test.ts"), sample.working + queued, info = sample.info), attaching = attaching) }
    }

    @Test
    fun infoLarge() = picture("agent-info-large-font", fontScale = 2f) {
        Page(view(AgentStatus.Finished, sample.finished, info = sample.info.copy(mode = "bypass permissions")))
    }

    private val agents = SampleSubAgents.items(SINCE)

    private fun header(name: String, fontScale: Float = 1f) = picture(name, fontScale) {
        val info = sample.info.copy(mode = null)
        val busy = TeamAction(TeamCount(2, 1, 0)) {}
        val done = TeamAction(TeamCount(0, 3, 0)) {}
        Column(Modifier.background(Nyx.colors.background)) {
            for ((status, shown, team) in listOf(
                Triple(AgentStatus.Finished, info, null),
                Triple(AgentStatus.Finished, info.copy(mode = "accept edits"), done),
                Triple(AgentStatus.Working(), info.copy(mode = "bypass permissions"), busy),
                Triple(AgentStatus.Waiting, info.copy(model = "Claude Opus 5.6 with a very long name"), null),
                Triple(AgentStatus.Stopped(), null, busy),
            )) {
                AgentTopBar("claude", shortStatusLine(status, rememberWords()), AgentSide.Chat, {}, {}, info = shown, onLook = {}, team = team)
            }
            AgentTopBar("an agent with quite a long name", shortStatusLine(AgentStatus.Working(), rememberWords()), AgentSide.Chat, {}, {}, info = info.copy(mode = "plan"), onLook = {}, team = busy)
        }
    }

    @Test
    fun header() = header("agent-header")

    @Test
    fun headerLarge() = header("agent-header-large-font", fontScale = 2f)

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun headerNarrow() = header("agent-header-narrow")

    @Test
    fun subAgents() = picture("agent-subagents") {
        Page(view(AgentStatus.Working("Waiting for Read the cart"), agents, info = sample.info).copy(agentsRunning = 3))
    }

    @Test
    fun subAgentsLarge() = picture("agent-subagents-large-font", fontScale = 2f) {
        Page(view(AgentStatus.Working(), agents).copy(agentsRunning = 1))
    }

    @Test
    fun subAgentAsks() = picture("agent-subagent-asks") {
        Page(view(AgentStatus.Waiting, agents, SampleSubAgents.ask(SINCE)))
    }

    /** The rows of a group, one with a name that is cut in its middle. */
    @Test
    fun subAgentsUnfolded() = picture("agent-subagents-unfolded", taps = listOf("3 agents · 1 working · 1 done · 1 failed")) {
        Page(view(AgentStatus.Working(), longNamed).copy(agentsRunning = 1))
    }

    @Test
    fun subAgentsAfter() = picture("agent-subagents-after") {
        Page(view(AgentStatus.Finished, agents.map { if (it is Step && it.agent != null) it.copy(agent = it.agent.copy(state = SubAgent.State.Done, ended = SINCE)) else it }))
    }

    private val longNamed = agents.map {
        if (it.id == SampleSubAgents.DONE) (it as Step).copy(agent = it.agent!!.copy(name = "Check the sessions table of the staging database and its copies in Oregon")) else it
    }

    private fun team(name: String, items: List<AgentItem>, fontScale: Float = 1f, ask: Boolean = false, running: Int = 1) {
        compose.show(dark = theme == "dark", fontScale) {
            Page(view(if (ask) AgentStatus.Waiting else AgentStatus.Working(), items, if (ask) SampleSubAgents.ask(SINCE) else null).copy(agentsRunning = running))
        }
        compose.onAllNodes(hasClickLabel("show them"))[0].performClick()
        compose.settle()
        pause(1_000)
        capture("$name-$theme")
    }

    @Test
    fun team() = team("agent-team", longNamed, running = 3)

    @Test
    fun teamAsks() = team("agent-team-asks", agents, ask = true)

    @Test
    fun teamLargeFont() = team("agent-team-large-font", longNamed + List(20) { AgentItem.Message("later $it", "Later message $it") }, fontScale = 2f)

    private fun sub(id: String, status: AgentStatus? = null, items: List<AgentItem>? = null): SubAgentView {
        val step = agents.find { it.id == id } as Step
        val talk = SampleSubAgents.of(id, SINCE)
        return SubAgentView(
            step.agent!!.name, step.copy(detail = SampleSubAgents.report), status ?: talk?.status ?: AgentStatus.Unavailable, items ?: talk?.items.orEmpty(),
            info = SampleSubAgents.info.takeIf { talk != null }, refusal = SampleSubAgents.REFUSAL.takeIf { talk == null }, now = SINCE,
        )
    }

    @Composable
    private fun SubPage(view: SubAgentView) = MainFrame(null, 0, {}) { bottom ->
        SubAgentPage(view, DrawnPictures, bottom, SubAgentActions({}, {}, {}, {}, {}, {}, {}))
    }

    @Test
    fun subAgentWorking() = picture("agent-subagent-working") { SubPage(sub(SampleSubAgents.RUNNING)) }

    @Test
    fun subAgentDone() = picture("agent-subagent-done") { SubPage(sub(SampleSubAgents.DONE)) }

    @Test
    fun subAgentReport() = picture("agent-subagent-report", taps = listOf("Report")) { SubPage(sub(SampleSubAgents.DONE)) }

    @Test
    fun subAgentRefused() = picture("agent-subagent-refused") { SubPage(sub(SampleSubAgents.FAILED)) }

    @Test
    fun subAgentReading() = picture("agent-subagent-loading") {
        SubPage(sub(SampleSubAgents.RUNNING, AgentStatus.Loading, emptyList()))
    }

    @Test
    fun nothingAsked() = picture("agent-empty") { Page(view(AgentStatus.Ready, emptyList())) }

    @Test
    fun reading() = picture("agent-loading") { Page(view(AgentStatus.Loading, emptyList())) }

    @Test
    fun stopped() = picture("agent-stopped") { Page(view(AgentStatus.Stopped(sample.STOPPED))) }

    @Test
    fun disconnected() = picture("agent-disconnected") {
        Page(permission.copy(status = AgentStatus.ReadOnly(AgentStatus.Waiting)))
    }

    @Test
    fun disconnectedChoice() = picture("agent-disconnected-choice") {
        Page(choice.copy(status = AgentStatus.ReadOnly(AgentStatus.Waiting)))
    }

    @Test
    fun noConversation() = picture("agent-unavailable") { Page(view(AgentStatus.Unavailable, emptyList())) }

    /** Only the bar: the terminal under it belongs to another screen. */
    @Test
    fun rawTerminal() = picture("agent-raw-terminal") {
        MainFrame(null, 0, {}) {
            Column {
                AgentTopBar("claude", statusLine(AgentStatus.Waiting, null, rememberWords()), AgentSide.Terminal, {}, {})
                TerminalStandIn()
            }
        }
    }

    @Test
    fun largeFont() = picture("agent-asks-permission-large-font", fontScale = 2f) { Page(permission) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = picture("landscape-agent-asks") { Page(permission) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscapeChoice() = picture("landscape-agent-asks-to-choose") { Page(choice) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscapeWorking() = picture("landscape-agent-working") {
        Page(view(AgentStatus.Working("Editing timeout.test.ts"), sample.working))
    }

    @Test
    @Config(qualifiers = TABLET)
    fun tabletLongAnswer() = picture("agent-long-answer-tablet") { Page(view(AgentStatus.Finished, SampleAnswers.long())) }

    @Test
    fun largeFontAnswer() = picture("agent-pictures-large-font", fontScale = 2f) { Page(view(AgentStatus.Working("Running pnpm test"), SampleAnswers.pictures())) }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun foldable() = picture("foldable-chat-and-raw-terminal") { Page(permission) { TerminalStandIn() } }

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = picture("agent-asks-permission-tablet") { Page(permission) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

internal fun hasClickLabel(label: String) = SemanticsMatcher("can be clicked to $label") {
    it.config.getOrNull(SemanticsActions.OnClick)?.label == label
}
