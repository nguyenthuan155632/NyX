package dev.nyx.android.notify

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.link.fake.SampleConversation
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.show
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

/** The notification states inside the app, named after their files in design/android/states. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class NoticeScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val migration = SampleConversation.permission(NOW - 60)
    private val notice = Notice(
        1, 1, 11, "api-server", "claude", Says.Asks(migration.question, migration), NOW - 60,
    )

    private fun picture(name: String, content: @Composable () -> Unit) {
        compose.show(theme == "dark", content = content)
        compose.mainClock.advanceTimeBy(700)
        capture("$name-$theme")
    }

    private fun card(name: String, phase: Phase) = picture(name) {
        MainFrame(Destination.Workspace, 1, {}) { bottom ->
            Box {
                WorkspaceScreen(
                    "MacBook Pro",
                    phase != Phase.Offline,
                    SampleWorkspace.waiting(NOW),
                    NOW,
                    bottom,
                    HomeActions({ _, _, _ -> }, {}, {}, {}, { _, _, _ -> }),
                )
                NoticeCard(Posted(notice, phase), NOW, Modifier.padding(12.dp)) {}
            }
        }
    }

    @Test
    fun notAllowedYet() = picture("notifications-empty-not-allowed-yet") { AllowNotificationsScreen({}, {}) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun notAllowedYetLandscape() =
        picture("notifications-empty-not-allowed-yet-landscape") { AllowNotificationsScreen({}, {}) }

    @Test
    fun sending() = card("notifications-loading-sending-the-answer", Phase.Sending("Approve"))

    @Test
    fun didNotArrive() =
        card("notifications-error-answer-didn-t-arrive", Phase.Failed(NoticeAction.Answer("Approve", Gives.Approval)))

    @Test
    fun linkLost() = card("notifications-disconnected-link-lost", Phase.Offline)

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
