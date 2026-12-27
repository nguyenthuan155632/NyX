package dev.nyx.android.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.LookAct
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class PageKeysTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `a text that the page did not take is in the field again, once`() {
        val acts = mutableListOf<LookAct>()
        var state by mutableStateOf(LookState())
        val actions = LookActions(act = { acts += it }, takeUntyped = { state = state.copy(untyped = null) })
        compose.setContent { NyxTheme { LookPage(LookView("Checkout", true, state, 0, online = true), 0.dp, actions) } }
        val field = compose.onNodeWithContentDescription("Type into the page")
        fun typed() = field.fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        field.performTextInput("a long address")
        compose.onNodeWithContentDescription("Type it").performClick()
        assertEquals(listOf<LookAct>(LookAct.Text("a long address")), acts)
        assertEquals("", typed())
        field.performTextInput("more")
        state = state.copy(untyped = "a long address")
        compose.waitForIdle()
        assertEquals("a long address more", typed())
        assertEquals(null, state.untyped)
        compose.onNodeWithContentDescription("Type it").performClick()
        assertEquals("only the person sends it", 2, acts.size)
    }
}
