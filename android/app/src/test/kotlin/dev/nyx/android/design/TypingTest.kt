package dev.nyx.android.design

import androidx.activity.ComponentActivity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class TypingTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var left = 0
    private val typing = Typing().apply {
        inField = true
        leave = { left++ }
    }

    @Test
    fun `the field is left when the keyboard goes by itself`() {
        typing.keyboard(up = false)
        assertEquals("it has not come up yet", 0, left)
        typing.keyboard(up = true)
        assertEquals(0, left)
        typing.keyboard(up = false)
        assertEquals(1, left)
    }

    @Test
    fun `a tap in the field while the keyboard still goes after a message is not undone by that`() {
        typing.keyboard(up = true)
        typing.putAway()
        assertEquals(1, left)
        // The person is in the field again before the keyboard is gone.
        typing.keyboard(up = false)
        assertEquals(1, left)
        typing.keyboard(up = true)
        typing.keyboard(up = false)
        assertEquals("with Back", 2, left)

        typing.keyboard(up = true)
        typing.putAway()
        typing.stayed()
        typing.keyboard(up = false)
        assertEquals("it came back before it was gone, and goes with Back later", 4, left)
    }

    @Test
    fun `the keyboard of another field is none of its business`() {
        typing.inField = false
        typing.keyboard(up = true)
        typing.keyboard(up = false)
        typing.putAway()
        assertEquals(0, left)
    }

    @Test
    fun `a finger ends the typing, a list that moves by itself does not`() {
        typing.drags.onPreScroll(Offset(0f, 9f), NestedScrollSource.SideEffect)
        typing.drags.onPreScroll(Offset(9f, 0f), NestedScrollSource.UserInput)
        assertEquals(0, left)
        assertEquals(Offset.Zero, typing.drags.onPreScroll(Offset(0f, 9f), NestedScrollSource.UserInput))
        assertEquals(1, left)
    }

    @Test
    fun `the field is not typed into any more when the app comes back`() {
        val hides = mutableListOf<String>()
        val keyboard = object : SoftwareKeyboardController {
            override fun show() = Unit
            override fun hide() {
                hides += "hide"
            }
        }
        compose.setContent {
            NyxTheme {
                CompositionLocalProvider(LocalSoftwareKeyboardController provides keyboard) {
                    ReplyField("Half a line", {}, "Reply", ReplyLabels("Reply", "Speak", "Send"), {})
                }
            }
        }
        val field = compose.onNodeWithContentDescription("Reply")
        field.performClick()
        field.assertIsFocused()
        compose.activityRule.scenario.moveToState(Lifecycle.State.CREATED)
        compose.activityRule.scenario.moveToState(Lifecycle.State.RESUMED)
        field.assertIsNotFocused()
        assertEquals(listOf("hide"), hides)
    }
}
