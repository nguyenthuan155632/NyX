package dev.nyx.android.screens

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import dev.nyx.android.agent.Page
import dev.nyx.android.agent.SINCE
import dev.nyx.android.agent.ask.TapGate
import dev.nyx.android.agent.view
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.settings.ThemeChoice
import dev.nyx.android.settings.ThemeSheet
import dev.nyx.android.usage.UsagePage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The main pages in each of the themes with a name. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ThemeScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(name: String, content: @Composable () -> Unit) {
        compose.show(Named.getValue(theme), content = content)
        compose.mainClock.advanceTimeBy(TapGate.RISE_MS + 100)
        capture("theme-$name-$theme")
    }

    @Test
    fun workspace() = picture("workspace") { Home(SampleWorkspace.waiting(SINCE), online = true) }

    @Test
    fun conversation() = picture("conversation") { Page(view(AgentStatus.Finished, SampleConversation.finished)) }

    @Test
    fun question() = picture("question") {
        Page(view(AgentStatus.Waiting, SampleConversation.tested, SampleConversation.permission(SINCE)))
    }

    @Test
    fun usage() = picture("usage") { UsagePage() }

    @Test
    fun chooser() = chooser("chooser")

    @Test
    fun chooserLargeFont() {
        // A sheet is a window of its own, which takes the size from the phone.
        RuntimeEnvironment.setFontScale(2f)
        chooser("chooser-large-font")
    }

    /** The clock runs by itself here: a sheet needs its window laid out before it slides in. */
    private fun chooser(name: String) {
        compose.show(Named.getValue(theme)) {
            MainFrame(Destination.Settings, 0, {}) { ThemeSheet(ThemeChoice.entries.first { fileName(it) == theme }, {}, {}) }
        }
        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        capture("theme-$name-$theme")
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = Named.keys.toList()
    }
}
