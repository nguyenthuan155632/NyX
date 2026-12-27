package dev.nyx.android.terminal

import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.settings.PaneText
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w892dp-h412dp-land-xhdpi")
class TerminalSideTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun `every button beside the picture of the panes has its full width`() {
        val place = SampleWorkspace.quiet(1_798_000_000).place(1, 1, 11)
        compose.setContent {
            NyxTheme { TerminalSide(place, FrameActions(conversation = {}, look = {})) { WidthButton(PaneText(PaneText.Mode.Fit), {}) } }
        }
        compose.onNodeWithContentDescription("All panes").assertExists()
        compose.onNodeWithContentDescription("Look at what it works on").assertWidthIsAtLeast(48.dp)
        compose.onNodeWithContentDescription("Readable size").assertWidthIsAtLeast(48.dp)
    }
}
