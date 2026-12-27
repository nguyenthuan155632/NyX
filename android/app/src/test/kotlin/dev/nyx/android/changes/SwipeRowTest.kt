package dev.nyx.android.changes

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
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

    @Before
    fun show() {
        compose.setContent {
            NyxTheme { SwipeRow("Stage", online, { done++ }) { Text("a row", Modifier.fillMaxWidth().height(60.dp)) } }
        }
        compose.waitForIdle()
    }

    private val row get() = compose.onNodeWithText("a row")
    private val left get() = row.fetchSemanticsNode().positionInRoot.x

    private fun pull(by: Float) = row.performTouchInput {
        down(center)
        repeat(10) { moveBy(androidx.compose.ui.geometry.Offset(by / 10, 0f)) }
    }

    @Test
    fun `let go early it returns and does nothing`() {
        pull(-60f)
        compose.waitForIdle()
        assertTrue("it follows the finger", left < -20f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0f, left)
        assertEquals(0, done)
    }

    @Test
    fun `drawn far enough it acts once and returns`() {
        pull(-250f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(1, done)
        assertEquals(0f, left)
    }

    @Test
    fun `a row whose drag is cut off returns too`() {
        pull(-60f)
        row.performTouchInput { cancel() }
        compose.waitForIdle()
        assertEquals(0f, left)
        assertEquals(0, done)
    }

    @Test
    fun `it returns when the connection is lost under the finger`() {
        pull(-60f)
        compose.waitForIdle()
        online = false
        compose.waitForIdle()
        assertEquals(0f, left)
        row.performTouchInput { up() }
        online = true
        compose.waitForIdle()
        assertEquals(0f, left)
        assertEquals(0, done)
    }

    @Test
    fun `it can be caught on its way back`() {
        pull(-60f)
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        row.performTouchInput { up() }
        compose.mainClock.advanceTimeBy(64)
        online = false
        compose.mainClock.advanceTimeBy(32)
        online = true
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertEquals("a break in the connection does not leave it there", 0f, left)
        pull(-60f)
        row.performTouchInput { up() }
        compose.waitForIdle()
        assertEquals(0f, left)
    }
}
