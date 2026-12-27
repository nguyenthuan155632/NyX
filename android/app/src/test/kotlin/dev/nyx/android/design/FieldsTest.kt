package dev.nyx.android.design

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FieldsTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `what is typed goes behind a text that came back meanwhile`() {
        var text by mutableStateOf("")
        compose.setContent { NyxTheme { NyxField(text, { text = it }, "Label", "Hint") } }
        val field = compose.onNode(hasSetTextAction())
        field.performClick()
        field.performTextInput("since")
        compose.runOnIdle { text = "it came back $text" }
        field.performTextInput(" and more")
        compose.runOnIdle { assertEquals("it came back since and more", text) }
        field.assertTextEquals("it came back since and more")
    }
}
