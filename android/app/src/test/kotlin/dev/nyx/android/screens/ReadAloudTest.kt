package dev.nyx.android.screens

import android.graphics.BitmapFactory
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.SavedStateHandle
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.agent.DrawnPictures
import dev.nyx.android.agent.Page
import dev.nyx.android.agent.SINCE
import dev.nyx.android.agent.ask.TapGate
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.agent.pictures.PictureViewer
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.agent.view
import dev.nyx.android.changes.ChangesModel
import dev.nyx.android.changes.ChangesScreen
import dev.nyx.android.changes.WrapStore
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.findings.FindingsScreen
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.Repo
import dev.nyx.android.link.Review
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.look.LookActions
import dev.nyx.android.look.LookPage
import dev.nyx.android.look.LookState
import dev.nyx.android.look.LookView
import dev.nyx.android.look.NotesActions
import dev.nyx.android.look.NotesPage
import dev.nyx.android.look.TargetSheet
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.settings.Key
import dev.nyx.android.settings.KeyRow
import dev.nyx.android.settings.KeyRowScreen
import dev.nyx.android.settings.MostKeys
import dev.nyx.android.pair.CodeEntry
import dev.nyx.android.pair.EnterCodeScreen
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Each page with as much on it as a busy Mac has, read as a screen reader does. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ReadAloudTest {
    @get:Rule
    val compose = createComposeRule()

    private fun show(content: @Composable () -> Unit) {
        compose.show(dark = false, content = content)
        compose.settle()
    }

    private fun reads(atLeast: Int, read: Int) = assertTrue("only $read elements were there", read >= atLeast)

    /** Six windows with thirty tabs each, and many that ask. */
    private fun busy(): Workspace {
        val window = SampleWorkspace.waiting(SINCE).windows.first()
        var next = 1_000L
        return Workspace(
            List(6) { w ->
                window.copy(id = w + 1L, number = w + 1, tabs = List(30) { window.tabs[it % window.tabs.size] }.map { tab ->
                    val ids = tab.panes.associate { it.id to next++ }
                    fun moved(layout: Layout): Layout = when (layout) {
                        is Layout.Leaf -> layout.copy(pane = ids.getValue(layout.pane))
                        is Layout.Split -> layout.copy(first = moved(layout.first), second = moved(layout.second))
                    }
                    tab.copy(id = next++, layout = moved(tab.layout), panes = tab.panes.map { it.copy(id = ids.getValue(it.id)) })
                })
            },
        )
    }

    private object NoAnswers : AskAnswers {
        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = Unit
        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) = Unit
    }

    @Composable
    private fun Home() = MainFrame(Destination.Workspace, 40, {}) { bottom ->
        WorkspaceScreen(
            macName = "Studio", online = true, workspace = busy(), now = SINCE, bottom = bottom,
            actions = HomeActions({ _, _, _ -> }, {}, {}, {}, { _, _, _ -> }, split = {}, answers = { NoAnswers }), lastSeen = SINCE,
        )
    }

    @Test
    fun home() {
        show { Home() }
        reads(100, compose.readAloudDown())
    }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun `home on a tablet`() {
        show { Home() }
        reads(100, compose.readAloudDown())
    }

    private val changes by lazy {
        val file = SampleChanges.apiServer.files.first().copy(discard = ChangedFile.Discard.Restore)
        val files = List(400) { file.copy(path = "src/deep/folder/file-$it.ts", staged = it % 4 == 0) }
        val repos = List(60) { SampleChanges.repos.first().copy(name = "repo-$it", id = if (it == 0) SampleChanges.repos.first().id else "/code/repo-$it") }
        ChangesModel(
            object : GitLink by FakeGitLink(mainScope(), { PANEL_NOW }) {
                override val repos: StateFlow<List<Repo>?> = MutableStateFlow(repos)
                override fun status(repo: String): StateFlow<Loaded<GitStatus>> = MutableStateFlow(Loaded.Ready(GitStatus(files)))
            },
            SavedStateHandle(),
        )
    }

    private fun showChanges() {
        val findings = FindingsModel(FakeFindingsLink(mainScope()) { PANEL_NOW })
        val wraps = WrapStore(ApplicationProvider.getApplicationContext())
        show { PanelHost(Destination.Changes) { bottom, actions -> ChangesScreen(changes, findings, wraps, PANEL_NOW, true, bottom, actions) } }
    }

    @Test
    fun `changes, and the sheet to commit`() {
        showChanges()
        reads(200, compose.readAloudDown())
        compose.onNodeWithText("Commit 100 files").performClick()
        compose.settle()
        reads(20, compose.readAloud())
    }

    @Test
    fun `all changes of 300 files are to be discarded`() {
        showChanges()
        compose.runOnUiThread { changes.discarding.askAll() }
        compose.settle()
        reads(20, compose.readAloud())
    }

    @Test
    fun findings() {
        val link = FakeFindingsLink(mainScope()) { PANEL_NOW }
        link.show(FakeFindingsLink.Scene.Findings)
        val review = (link.reviews.value as Loaded.Ready<List<Review>>).value.first()
        val many = review.copy(findings = List(400) { review.findings[it % review.findings.size].copy(id = "f$it") })
        val model = FindingsModel(object : FindingsLink by link {
            override val reviews: StateFlow<Loaded<List<Review>>> = MutableStateFlow(Loaded.Ready(listOf(many)))
        })
        show { PanelHost(Destination.Findings) { bottom, actions -> FindingsScreen(model, PANEL_NOW, true, bottom, actions) } }
        reads(150, compose.readAloudDown())
        compose.runOnUiThread { model.open(model.listed.first()) }
        compose.settle()
        reads(20, compose.readAloudDown(2))
    }

    /** Everything an answer can hold, three hundred times. */
    private val long: List<AgentItem> = List(300) { n ->
        when (n % 5) {
            0 -> AgentItem.Prompt("p$n", "Look at these.", List(4) { PictureRef("p$n-$it", width = 640, height = 480) }, queued = n > 290)
            1 -> AgentItem.Message("m$n", "# Done\n\n- one\n- [two](https://example.org)\n\n```kotlin\nval a = 1\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |")
            2 -> Step("r$n", Step.Kind.Run, "Ran the tests", result = "1 failed", failed = true, excerpt = "FAIL\n".repeat(6))
            3 -> Step("a$n", Step.Kind.Other, "Look around", agent = SubAgent(name = "Look around $n", state = SubAgent.State.Running, started = SINCE))
            else -> Step("e$n", Step.Kind.Edit, "Edited timeout.ts", added = 4, removed = 1, pictures = List(3) { PictureRef("e$n-$it", width = 640, height = 480) })
        }
    }

    @Test
    fun `a conversation, its subagents and its commands`() {
        val commands = List(300) { AgentCommand("/command-$it") }
        show { Page(view(AgentStatus.Working("Editing"), long), commands = CommandBook { commands }) }
        reads(40, compose.readAloud())
        compose.onNodeWithContentDescription("60 agents working", substring = true).performClick()
        compose.settle()
        reads(60, compose.readAloudDown(3))
    }

    @Test
    fun `a choice of forty`() {
        val ask = AgentAsk.Choice("c", "Which one?", List(40) { AgentAsk.Option("Option $it", "What it does") }, since = SINCE)
        show { Page(view(AgentStatus.Waiting, long, ask)) }
        compose.mainClock.advanceTimeBy(TapGate.RISE_MS + 100)
        reads(60, compose.readAloud())
    }

    @Test
    fun `something to approve that cannot be undone`() {
        show { Page(view(AgentStatus.Waiting, long, SampleConversation.risky(SINCE))) }
        reads(20, compose.readAloud())
        compose.onNodeWithText("Approve once").performClick()
        compose.settle()
        reads(20, compose.readAloud())
    }

    @Test
    fun `the pictures of a conversation`() {
        val shots = List(60) { Shot("e$it", PictureRef("s$it", "shot-$it.png", width = 640, height = 480)) }
        show { PictureViewer(shots, shots[30], DrawnPictures, online = true) {} }
        reads(5, compose.readAloud())
    }

    @Test
    fun `a page of the Mac, and all there is to look at`() {
        val scope = CoroutineScope(Dispatchers.Unconfined)
        val look = FakeLookLink(scope, FakeLink(scope) { SINCE }.apply { show(FakeLink.Scene.NothingWaiting) }, Dispatchers.Unconfined) { SINCE * 1_000 }
        val offers = runBlocking { look.targets().getOrThrow() }
        val target = LookTarget(LookTarget.Kind.Pane, SampleWorkspace.WEB_PAGE)
        val shot = runBlocking { look.shot(target, 800).getOrThrow() }
        val picture = BitmapFactory.decodeByteArray(shot.picture.bytes, 0, shot.picture.bytes.size).asImageBitmap()
        show {
            val state = LookState(picture, shot.picture, SINCE * 1_000, loading = false, live = true)
            MainFrame(null, 0, {}) { LookPage(LookView("Checkout", true, state, SINCE * 1_000, online = true), it, LookActions(back = {})) }
            TargetSheet(Loaded.Ready(List(60) { offers[it % offers.size] }), SampleWorkspace.quiet(SINCE), target, {}, {})
        }
        reads(80, compose.readAloud())
    }

    @Test
    fun `what the Mac sent`() {
        val notes = List(100) { PhoneNote(it + 1L, "Test run $it", pane = 21, at = SINCE - it, picture = PhoneNote.Size(1600, 1000)) }
        show { MainFrame(null, 0, {}) { NotesPage(notes, SampleWorkspace.quiet(SINCE), DrawnPictures, true, SINCE, it, NotesActions({}, { _, _, _ -> }, {})) } }
        reads(40, compose.readAloudDown())
    }

    @Test
    fun `the keys over the keyboard`() {
        show { MainFrame(null, 0, {}) { KeyRowScreen(KeyRow(Key.entries.take(MostKeys), buzz = true), it, {}, {}) } }
        reads(40, compose.readAloud())
    }

    @Test
    fun `the code to pair with`() {
        show { EnterCodeScreen("studio.tail1234.ts.net", {}, CodeEntry("K7M"), {}, {}, {}, {}) }
        reads(5, compose.readAloud())
    }
}
