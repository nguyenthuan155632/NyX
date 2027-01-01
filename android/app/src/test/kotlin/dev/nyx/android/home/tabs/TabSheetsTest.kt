package dev.nyx.android.home.tabs

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.fake.changeTab
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The sheets about a tab after the system ended the app, when it is not known for a while which tabs there are. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TabSheetsTest {
    @get:Rule
    val compose = createComposeRule()

    private val saved = SavedStateHandle()
    private val all = SampleWorkspace.quiet(1_800_000_000L)
    private val tabs get() = all.windows.first().tabs
    private var workspace by mutableStateOf<Workspace?>(all)
    private var run by mutableStateOf<String?>("a")
    private lateinit var asked: TabsModel
    private val mac = Mac()
    private val said = mutableListOf<String>()

    private fun show() = StateRestorationTester(compose).also {
        it.setContent {
            asked = remember { TabsModel({ mac }, phoneWords(), { run }, { said += it }, saved) }
            NyxTheme { TabSheets(asked, workspace, run, online = true) }
        }
    }

    private fun StateRestorationTester.endsTheApp() {
        compose.runOnUiThread {
            workspace = null
            run = null
        }
        compose.waitForIdle()
        emulateSavedInstanceStateRestore()
    }

    private fun isBack(word: String = "a") {
        compose.runOnUiThread {
            run = word
            workspace = all
        }
        compose.waitForIdle()
    }

    private val field get() = compose.onNodeWithContentDescription("Name of the tab")

    @Test
    fun `a name that was being written is there again, and only for its tab`() {
        val system = show()
        compose.runOnUiThread { asked.beginRename(tabs[0]) }
        field.performTextReplacement("Payments")
        system.emulateSavedInstanceStateRestore()
        field.assertTextContains("Payments")
        compose.runOnUiThread { workspace = null }
        compose.waitForIdle()
        system.emulateSavedInstanceStateRestore()
        isBack()
        field.assertIsDisplayed()
        compose.runOnUiThread { asked.beginRename(tabs[1]) }
        field.assertTextContains("web")
    }

    @Test
    fun `the question whether to close is there again`() {
        val system = show()
        compose.runOnUiThread { asked.close(tabs[0]) }
        compose.onNodeWithText("pnpm dev").assertIsDisplayed()
        system.endsTheApp()
        compose.onNodeWithText("pnpm dev").assertDoesNotExist()
        isBack()
        compose.onNodeWithText("pnpm dev").assertIsDisplayed()
    }

    @Test
    fun `in another run of NyX the same number is another tab`() {
        val system = show()
        compose.runOnUiThread { asked.close(tabs[0]) }
        compose.waitForIdle()
        system.endsTheApp()
        isBack("b")
        compose.onNodeWithText("pnpm dev").assertDoesNotExist()
        assertNull(asked.closing)
    }

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        compose.waitForIdle()
    }

    @Test
    fun `the yes is to what was listed, and when something else runs by then it is asked again`() {
        show()
        compose.runOnUiThread { asked.close(tabs[0]) }
        mac.runs = TabClosing.Running(listOf("vim"), listed = "b2")
        tap("Close tab")
        compose.onNodeWithText("vim").assertIsDisplayed()
        compose.onNodeWithText("pnpm dev").assertDoesNotExist()
        compose.onNodeWithText("What runs in the tab has changed, so it was not closed.").assertIsDisplayed()
        assertEquals("not by itself", listOf(false to null, true to "a1"), mac.closed)
        mac.runs = null
        tap("Close tab")
        assertEquals(true to "b2", mac.closed.last())
        assertNull(asked.closing)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `it is asked again also when the sheet was put away meanwhile`() {
        show()
        compose.runOnUiThread { asked.close(tabs[0]) }
        mac.answers = CompletableDeferred()
        tap("Close tab")
        compose.runOnUiThread { asked.endClose() }
        mac.runs = TabClosing.Running(listOf("vim"), listed = "b2")
        compose.runOnUiThread { mac.answers?.complete(Unit) }
        compose.onNodeWithText("vim").assertIsDisplayed()
    }

    @Test
    fun `a Mac that lists nothing is told to close by force alone`() {
        mac.runs = TabClosing.Running(listOf("pnpm dev"))
        show()
        compose.runOnUiThread { asked.close(tabs[0]) }
        compose.waitForIdle()
        mac.runs = null
        tap("Close tab")
        assertEquals(listOf(false to null, true to null), mac.closed)
        assertNull(asked.closing)
    }

    @Test
    fun `an answer from before NyX was started again asks for no other tab`() {
        show()
        mac.answers = CompletableDeferred()
        compose.runOnUiThread { asked.close(tabs[0]) }
        compose.runOnUiThread {
            run = "b"
            mac.answers?.complete(Unit)
        }
        compose.waitForIdle()
        compose.onNodeWithText("pnpm dev").assertDoesNotExist()
        assertNull(asked.closing)
    }

    /** The answer got lost, but the Mac had done it. */
    @Test
    fun `after a try the name from before can be given back`() {
        show()
        compose.runOnUiThread { asked.beginRename(tabs[0]) }
        field.performTextReplacement("Payments")
        mac.lost = true
        tap("Save")
        compose.onNodeWithText("no answer", substring = true).assertIsDisplayed()
        compose.runOnUiThread { workspace = all.changeTab(tabs[0].id) { it.copy(title = "Payments", named = true) } }
        field.performTextReplacement(tabs[0].title)
        mac.lost = false
        tap("Save")
        assertEquals(listOf("Payments", tabs[0].title), mac.names)
        assertNull(asked.renaming)
    }

    private class Mac : TabsLink {
        var runs: TabClosing.Running? = TabClosing.Running(listOf("pnpm dev"), listed = "a1")
        var answers: CompletableDeferred<Unit>? = null
        var lost = false
        val closed = mutableListOf<Pair<Boolean, String?>>()
        val names = mutableListOf<String>()

        override suspend fun options() = error("not asked for")
        override suspend fun projects() = error("not asked for")
        override suspend fun addProjects(path: String) = error("not asked for")
        override suspend fun removeProjects(id: String) = error("not asked for")
        override suspend fun start(new: TabOrder) = error("not asked for")
        override suspend fun rename(tab: Long, name: String): Result<Unit> {
            names += name
            return if (lost) Result.failure(IllegalStateException("There was no answer.")) else Result.success(Unit)
        }

        override suspend fun close(tab: Long, force: Boolean, listed: String?): Result<TabClosing> {
            closed += force to listed
            answers?.await()
            return Result.success(runs ?: TabClosing.Closed)
        }
    }
}
