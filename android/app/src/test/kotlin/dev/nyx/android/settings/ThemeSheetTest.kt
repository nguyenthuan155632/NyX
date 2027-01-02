package dev.nyx.android.settings

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.screens.PHONE
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** There are more themes than a phone has room for. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ThemeSheetTest {
    @get:Rule
    val compose = createComposeRule()

    private var theme by mutableStateOf(ThemeChoice.System)

    private fun open(chosen: ThemeChoice) {
        theme = chosen
        compose.setContent { NyxTheme { ThemeSheet(theme, { theme = it }, {}) } }
        compose.waitForIdle()
    }

    @Test
    fun `the last theme is in view when it is the chosen one`() {
        open(ThemeChoice.Shift)
        compose.onNodeWithText("Shift").assertIsDisplayed().assertIsSelected()
        compose.onNodeWithText("Same as phone").assertIsNotDisplayed()
    }

    @Test
    fun `it opens at its top for the first ones, and stays where it is when another is chosen`() {
        open(ThemeChoice.Dark)
        compose.onNodeWithText("Theme").assertIsDisplayed()
        compose.onNodeWithText("Foil").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Foil").assertIsSelected()
        compose.onNodeWithText("Theme").assertIsDisplayed()
    }
}
