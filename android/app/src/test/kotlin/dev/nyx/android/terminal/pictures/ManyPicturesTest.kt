package dev.nyx.android.terminal.pictures

import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermPicture
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen
import dev.nyx.android.settings.TerminalFont
import dev.nyx.android.terminal.DarkTerminal
import dev.nyx.android.terminal.SurfaceActions
import dev.nyx.android.terminal.TerminalKeyboard
import dev.nyx.android.terminal.TerminalState
import dev.nyx.android.terminal.TerminalSurface
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A screen full of small pictures, as it is told to a screen reader or to anything else that reads the screen. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class ManyPicturesTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `more pictures than an element can have actions are no trouble`() {
        val lines = List(20) { TermLine(listOf(TermRun("line $it"))) }
        val pictures = List(100) { TermPicture("p$it", it / 10, it % 10 * 4, 1, 3, 64, 64) }
        val terminal = TerminalState(null, TermScreen(40, 20, lines, pictures = pictures))
        val opened = mutableListOf<String>()
        compose.setContent {
            NyxTheme(false) {
                TerminalSurface(
                    terminal, DarkTerminal, TerminalFont.JetBrainsMono, 12f, showCursor = false, sink = null, TerminalKeyboard(), SurfaceActions(),
                    Modifier.size(400.dp, 600.dp), onPicture = { opened += it.id },
                )
            }
        }
        val node = compose.onNodeWithContentDescription("Terminal").fetchSemanticsNode()
        assertEquals("all of them are in view", 100, terminal.pictures.toOpen().size)
        val view = (node.root as ViewRootForTest).view
        val info: AccessibilityNodeInfo? = compose.runOnUiThread { view.accessibilityNodeProvider.createAccessibilityNodeInfo(node.id) }
        val actions = info!!.actionList.filter { it.label?.startsWith("Open picture") == true }
        assertEquals("Open picture 1", actions.first().label)
        compose.runOnUiThread { view.accessibilityNodeProvider.performAction(node.id, actions.last().id, null) }
        assertEquals(listOf("p${actions.size - 1}"), opened)
    }
}
