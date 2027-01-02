package dev.nyx.android.usage

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.ThemeScreenshots
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.show
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L
private const val HOUR = 3_600L

/** How much the agents have used, in each state of the page. [ThemeScreenshots] has it in the themes with a name. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class UsageScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(
        name: String,
        usage: Loaded<Usage> = Loaded.Ready(SOME_USAGE),
        online: Boolean = true,
        refused: String? = null,
        fontScale: Float = 1f,
    ) {
        compose.show(theme == "dark", fontScale) { UsagePage(usage, online, refused) }
        compose.mainClock.advanceTimeBy(200)
        capture("$name-$theme")
    }

    @Test
    fun usage() = picture("usage")

    @Test
    fun largeFont() = picture("usage-large-font", fontScale = 2f)

    @Test
    fun errors() = picture("usage-errors", Loaded.Ready(WITH_ERRORS))

    @Test
    fun errorsLargeFont() = picture("usage-errors-large-font", Loaded.Ready(WITH_ERRORS), fontScale = 2f)

    @Test
    fun loading() = picture("usage-loading", Loaded.Loading)

    @Test
    fun failed() = picture("usage-failed", Loaded.Failed("Couldn’t read the usage: the Mac did not answer in time."))

    @Test
    fun nothingNewer() = picture("usage-nothing-newer", refused = "Couldn’t read the usage: the Mac did not answer in time.")

    @Test
    fun offline() = picture("usage-offline", online = false)

    @Test
    fun offlineUnread() = picture("usage-offline-unread", Loaded.Loading, online = false)

    @Test
    fun none() = picture("usage-none", Loaded.Ready(Usage()))

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = picture("landscape-usage")

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun tablet() = picture("tablet-usage")

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

@Composable
internal fun UsagePage(usage: Loaded<Usage> = Loaded.Ready(SOME_USAGE), online: Boolean = true, refused: String? = null) = MainFrame(null as Destination?, 0, {}) {
    val view = UsageView("MacBook Pro", online, NOW - 60, usage, busy = online && usage is Loaded.Loading, refused, NOW)
    UsageScreen(view, it, UsageActions({}, {}, {}, {}, {}))
}

/** Each colour of a bar, a model of its own, and the two ways to know it. */
internal val SOME_USAGE = Usage(
    listOf(
        ProgramUsage(
            "claude",
            listOf(
                UsageWindow(300, 12, NOW + 2 * HOUR + 300),
                UsageWindow(10_080, 74, NOW + 35 * HOUR),
                UsageWindow(10_080, 91, NOW + 35 * HOUR, "Opus", NOW - 2 * HOUR),
            ),
            ProgramUsage.STATUS,
            NOW - 200,
            "max",
        ),
        ProgramUsage("codex", listOf(UsageWindow(300, 0), UsageWindow(10_080, 100, NOW + 30)), ProgramUsage.ACCOUNT, NOW, "plus"),
    ),
)

/** One beside windows, one without any, and an agent that is new. */
private val WITH_ERRORS = Usage(
    listOf(
        ProgramUsage(
            "claude",
            listOf(UsageWindow(300, 88, NOW - 60), UsageWindow(300, 20, NOW + HOUR, "Opus"), UsageWindow(10_080, 55, NOW + 96 * HOUR, "Opus"), UsageWindow(10_080, 41, NOW + 96 * HOUR), UsageWindow(10_080, 3, NOW + 96 * HOUR, "A-Model-With-A-Long-Name")),
            ProgramUsage.ACCOUNT,
            NOW - 3 * HOUR - 300,
            "max",
            "The login of Claude Code on the Mac is over: use Claude Code there once, which renews it.",
        ),
        ProgramUsage("codex", error = "Codex is not signed in on the Mac with a ChatGPT account: run codex login there."),
        ProgramUsage("another"),
    ),
)
