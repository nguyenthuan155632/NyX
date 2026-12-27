package dev.nyx.android.changes

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SwipeRowTest {
    @get:Rule
    val compose = createComposeRule()

    private var online by mutableStateOf(true)
    private var done = 0
    private var both by mutableStateOf(false)
    private var undone = 0
    private val left = SwipeAction("Discard", Glyphs.Minus, grave = true) { undone++ }

    @Before
    fun show() {
        compose.setContent {
            NyxTheme { SwipeRow(SwipeAction("Stage", Glyphs.Plus) { done++ }, left.takeIf { both }, online) { Text("a row", Modifier.fillMaxWidth().height(60.dp)) } }
        }
        compose.waitForIdle()
    }

    private val row get() = compose.onNodeWithText("a row")
    private val at get() = row.fetchSemanticsNode().positionInRoot.x

    private fun pull(by: Float, down: Float = 0f) = row.performTouchInput {
        down(center)
        repeat(10) { moveBy(Offset(by / 10, down / 10)) }
    }

    @Test
    fun `let go early it returns and does nothing`() {
        pull(60f)
        compose.waitForIdle()
        assertTrue("it follows the finger", at > 20f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0f, at)
        assertEquals(0, done)
    }

    @Test
    fun `drawn far enough it acts once and returns`() {
        pull(250f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(1, done)
        assertEquals(0f, at)
    }

    @Test
    fun `a row whose drag is cut off returns too`() {
        pull(60f)
        row.performTouchInput { cancel() }
        compose.waitForIdle()
        assertEquals(0f, at)
        assertEquals(0, done)
    }

    @Test
    fun `it returns when the connection is lost under the finger`() {
        pull(60f)
        compose.waitForIdle()
        online = false
        compose.waitForIdle()
        assertEquals(0f, at)
        row.performTouchInput { up() }
        online = true
        compose.waitForIdle()
        assertEquals(0f, at)
        assertEquals(0, done)
    }

    @Test
    fun `it can be caught on its way back`() {
        pull(60f)
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        row.performTouchInput { up() }
        compose.mainClock.advanceTimeBy(64)
        online = false
        compose.mainClock.advanceTimeBy(32)
        online = true
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals("a break in the connection does not leave it there", 0f, at)
        pull(60f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0f, at)
    }

    @Test
    fun `a side without an action does not give way`() {
        pull(-250f)
        compose.waitForIdle()
        assertEquals(0f, at)
        row.performTouchInput { up() }
        assertEquals(0 to 0, done to undone)
        both = true
        compose.waitForIdle()
        pull(-250f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0 to 1, done to undone)
        assertEquals(0f, at)
    }

    @Test
    fun `drawn back before it is let go it does nothing`() {
        both = true
        compose.waitForIdle()
        pull(250f)
        row.performTouchInput { repeat(10) { moveBy(Offset(-24f, 0f)) } }
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0 to 0, done to undone)
    }

    @Test
    fun `what goes more down than aside is for the list`() {
        pull(200f, down = 200f)
        compose.waitForIdle()
        assertEquals(0f, at)
        row.performTouchInput { up() }
        assertEquals(0, done)
    }

    @Test
    fun `the edges of the screen are for the system`() {
        val edges = Edges(left = 60, right = 40, width = 1080)
        assertEquals(listOf(true, false, false, true), listOf(20f, 61f, 1039f, 1060f).map(edges::holds))
        assertEquals("with buttons there are none", listOf(false, false), listOf(0f, 1080f).map(Edges(0, 0, 1080)::holds))
    }
}
