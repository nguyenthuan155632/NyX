package dev.nyx.android.design

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.show
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class HoldButtonTest {
    @get:Rule
    val compose = createComposeRule()

    private var held = 0
    private var what by mutableStateOf(1)
    private var enabled by mutableStateOf(true)
    private val button get() = compose.onNodeWithContentDescription("Approve")

    private fun show() = compose.show(false) { HoldButton(what, HoldWords("Hold to approve", "Approve", "Confirm"), { held++ }, enabled = enabled, why = "Not now.") }

    private fun pass(millis: Long) {
        // See `settle`.
        Snapshot.sendApplyNotifications()
        compose.mainClock.advanceTimeBy(millis)
        Snapshot.sendApplyNotifications()
        compose.mainClock.advanceTimeBy(50)
    }

    @Test
    fun `it has to be held, and does it once`() {
        show()
        button.performTouchInput { down(center) }
        pass(HOLD_MS - 150)
        assertEquals(0, held)
        pass(200)
        assertEquals(1, held)
        pass(3_000)
        button.performTouchInput { up() }
        pass(100)
        assertEquals(1, held)
    }

    @Test
    fun `a tap only says what to do`() {
        show()
        button.performTouchInput { down(center) }
        pass(100)
        button.performTouchInput { up() }
        pass(100)
        assertEquals(0, held)
        compose.onAllNodesWithText("Hold to approve")[0].assertExists()
        pass(7_000)
        compose.onNodeWithText("Hold to approve").assertDoesNotExist()
    }

    @Test
    fun `nothing comes of it when another thing is under the finger by then`() {
        show()
        button.performTouchInput { down(center) }
        pass(HOLD_MS - 200)
        compose.runOnUiThread { what = 2 }
        pass(1_000)
        assertEquals(0, held)
    }

    @Test
    fun `who cannot hold presses twice, for the same thing`() {
        show()
        button.performSemanticsAction(SemanticsActions.OnClick)
        pass(100)
        assertEquals(0, held)
        compose.onNodeWithContentDescription("Confirm").assertExists()
        compose.runOnUiThread { what = 2 }
        pass(100)
        button.performSemanticsAction(SemanticsActions.OnClick)
        pass(100)
        assertEquals("it was another thing that was asked about", 0, held)
        compose.onNodeWithContentDescription("Confirm").performSemanticsAction(SemanticsActions.OnClick)
        pass(100)
        assertEquals(1, held)
    }

    @Test
    fun `it says why it does nothing`() {
        enabled = false
        show()
        button.assertIsNotEnabled()
        button.performTouchInput { down(center) }
        pass(1_000)
        assertEquals(0, held)
        compose.onNodeWithText("Not now.").assertExists()
    }
}
