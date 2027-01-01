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
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.words.phoneWords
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

    private fun show() = StateRestorationTester(compose).also {
        it.setContent {
            asked = remember { TabsModel({ Running }, phoneWords(), { run }, {}, saved) }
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

    private object Running : TabsLink {
        override suspend fun options() = error("not asked for")
        override suspend fun start(new: TabOrder) = error("not asked for")
        override suspend fun rename(tab: Long, name: String) = Result.success(Unit)
        override suspend fun close(tab: Long, force: Boolean) = Result.success<TabClosing>(TabClosing.Running(listOf("pnpm dev")))
    }
}
