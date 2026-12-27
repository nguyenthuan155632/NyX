package dev.nyx.android.screens

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.lifecycle.SavedStateHandle
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.changes.ChangesModel
import dev.nyx.android.changes.ChangesScreen
import dev.nyx.android.changes.FileKey
import dev.nyx.android.changes.WrapStore
import dev.nyx.android.changes.discard.NOTE_MS
import dev.nyx.android.changes.key
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.link.GitLink
import dev.nyx.android.link.Repo
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeGitLink
import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.main.Destination
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** Every page and state of the designs of the Git panel. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ChangesScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private var writes: suspend () -> Result<String> = { Result.success(SampleChanges.message) }
    private val said = MutableStateFlow<List<Repo>?>(SampleChanges.repos)
    private val model by lazy {
        ChangesModel(object : GitLink by FakeGitLink(mainScope(), { PANEL_NOW }) {
            override val repos: StateFlow<List<Repo>?> = said
            override suspend fun writeMessage(repo: String) = writes()
        }, SavedStateHandle())
    }
    private val findings by lazy { FindingsModel(FakeFindingsLink(mainScope()) { PANEL_NOW }) }
    private val wraps by lazy { WrapStore(ApplicationProvider.getApplicationContext()) }
    private val timeout = FileKey("src/auth/timeout.ts", staged = true)

    @Before
    fun hours() = holdTimeZone()

    private fun show(online: Boolean = true, fontScale: Float = 1f, wait: Boolean = true) {
        compose.show(theme == "dark", fontScale) {
            PanelHost(Destination.Changes) { bottom, actions ->
                ChangesScreen(model, findings, wraps, PANEL_NOW, online, bottom, actions)
            }
        }
        if (wait) compose.settle()
    }

    private fun take(name: String) = capture("changes-$name-$theme")

    private fun openTimeout(wrap: Boolean = true) {
        wraps.choose(wrap)
        show()
        model.open(timeout)
        compose.settle()
    }

    @Test
    fun files() {
        show()
        take("files")
    }

    /** A row under a finger that has drawn it [by] so many pixels. */
    private fun drawn(name: String, file: String, by: Float) {
        show()
        compose.onNodeWithText(file).performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(by / 10, 0f)) }
        }
        compose.settle()
        take(name)
    }

    @Test
    fun rowHalfToStage() = drawn("row-half-stage", "timeout.test.ts", 150f)

    @Test
    fun rowReadyToStage() = drawn("row-ready-stage", "timeout.test.ts", 330f)

    @Test
    fun lastRowReadyToStage() = drawn("row-last-stage", "legacy.ts", 330f)

    @Test
    fun rowReadyToUnstage() = drawn("row-ready-unstage", "session.ts", 330f)

    @Test
    fun rowHalfToDiscard() = drawn("row-half-discard", "timeout.test.ts", -190f)

    @Test
    fun rowReadyToDiscard() = drawn("row-ready-discard", "legacy.ts", -330f)

    /** Drawing the row to its end only asks. */
    @Test
    fun discardAsks() {
        show()
        compose.onNodeWithText("legacy.ts").performTouchInput { swipeLeft() }
        compose.settle()
        compose.onNodeWithText("It goes back to the last commit.").assertExists()
        compose.onNodeWithText("In the repository api-server").assertExists()
        take("discard-asks")
        assertEquals(3, model.groups.unstaged.size)
        compose.onNodeWithText("Cancel").performClick()
        compose.settle()
        assertEquals(null, model.discarding.question)
        assertEquals(3, model.groups.unstaged.size)
    }

    @Test
    fun discardAllAsks() {
        show()
        compose.onNodeWithContentDescription("More").performClick()
        compose.settle()
        take("discard-menu")
        compose.onNodeWithText("Discard all…").performClick()
        compose.settle()
        take("discard-all-asks")
        compose.onNodeWithText("Discard").performClick()
        compose.settle()
        take("discarded")
        compose.mainClock.advanceTimeBy(NOTE_MS)
        compose.onNodeWithText("Undo").assertDoesNotExist()
        compose.onNodeWithText("Undo last discard").performClick()
        compose.settle()
        assertEquals(3, model.groups.unstaged.size)
        take("discard-undone")
    }

    @Test
    fun discardRefused() {
        show()
        model.discarding.ask(model.groups.unstaged.first())
        val question = model.discarding.question!!
        model.discarding.discard(question.copy(files = question.files.map { it.copy(path = "src/gone.ts") }))
        compose.settle()
        take("discard-refused")
    }

    @Test
    fun discardFromTheDiff() {
        show()
        model.open(model.groups.unstaged.first().key)
        compose.settle()
        take("discard-in-diff")
        compose.onNodeWithContentDescription("Discard the changes to timeout.test.ts").performClick()
        compose.settle()
        compose.onNodeWithText("Discard the changes to timeout.test.ts?").assertExists()
    }

    @Test
    fun openedWithoutTheMac() {
        said.value = null
        show(online = false)
        compose.onNodeWithText("Nothing to show yet").assertExists()
        compose.onNodeWithText("No repository").assertDoesNotExist()
        take("never-read")
    }

    @Test
    fun withoutRepositories() {
        said.value = emptyList()
        show()
        compose.onNodeWithText("No repository").assertExists()
    }

    @Test
    fun wrapped() {
        openTimeout()
        take("diff-wrapped")
    }

    @Test
    fun sideways() {
        openTimeout(wrap = false)
        take("diff-sideways")
        compose.onNodeWithText("Line 47, refresh").performTouchInput { swipeLeft() }
        compose.settle()
        take("diff-sideways-moved")
    }

    @Test
    fun otherLanguage() {
        show()
        model.open(FileKey("src/auth/session.ts", staged = true))
        compose.settle()
        take("diff-another-file")
    }

    @Test
    fun commit() {
        show()
        model.type(SampleChanges.message)
        compose.settle()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Commit 2 files").performClick()
        compose.waitForIdle()
        take("commit")
    }

    @Test
    fun nothingWritten() {
        writes = { Result.failure(Exception("The agent stopped without a message: look at its conversation.")) }
        show()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Commit 2 files").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Ask claude to write it").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("The agent stopped", substring = true).assertExists()
        take("commit-nothing-written")
    }

    @Test
    fun empty() {
        show()
        model.choose(SampleChanges.INFRA)
        compose.settle()
        take("empty")
    }

    @Test
    fun loading() {
        show(wait = false)
        take("loading")
    }

    @Test
    fun refused() {
        show()
        model.type("Please refuse this")
        model.commit()
        compose.settle()
        take("refused")
    }

    @Test
    fun offline() {
        show(online = false)
        take("offline")
    }

    @Test
    fun chooser() {
        show()
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("api-server").performClick()
        compose.waitForIdle()
        take("chooser")
    }

    @Test
    fun largeFont() {
        show(fontScale = 1.6f)
        take("files-large-font")
    }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() {
        show()
        take("landscape")
    }

    @Test
    @Config(qualifiers = WIDE_TABLET)
    fun tablet() {
        show()
        model.type("Refresh the token before it expires")
        compose.settle()
        take("tablet")
    }

    @Test
    @Config(qualifiers = "w600dp-h900dp-xhdpi")
    fun narrowTablet() {
        show()
        take("narrow-tablet")
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
