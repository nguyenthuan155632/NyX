package dev.nyx.android.settings

import androidx.compose.runtime.Composable
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import dev.nyx.android.link.MacInfo
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.TABLET
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.show
import dev.nyx.android.words.phoneWords
import java.time.ZoneId
import java.time.ZonedDateTime
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private val Zone = ZoneId.systemDefault()
private val Now = ZonedDateTime.of(2026, 12, 17, 14, 40, 0, 0, Zone).toEpochSecond()
private val LastSeen = ZonedDateTime.of(2026, 12, 17, 14, 32, 0, 0, Zone).toEpochSecond()
private val Paired = ZonedDateTime.of(2026, 12, 12, 9, 0, 0, 0, Zone).toEpochSecond()
private const val MAC = "MacBook Pro"

/** The pictures carry the names of the files in design/android/settings and design/android/states. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class SettingsScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val connected = MacStatus.Connected(MAC, MacInfo.Route.Tailscale)
    private val english = VoiceStatus("en-US", "English (US)")
    private val info = MacInfo("macbook-pro", "100.64.0.12", MacInfo.Route.Tailscale, Paired, null)

    private fun page(name: String, destination: Destination?, waiting: Int = 0, fontScale: Float = 1f, content: @Composable (Dp) -> Unit) {
        compose.show(theme == "dark", fontScale) { MainFrame(destination, waiting, {}, content = content) }
        capture("$name-$theme")
    }

    private fun home(name: String, mac: MacStatus, voice: VoiceStatus = english, waiting: Int = 0, fontScale: Float = 1f) =
        page(name, Destination.Settings, waiting, fontScale) {
            SettingsScreen(mac, Settings(), voice, true, Now, it, SettingsActions(projects = {}))
        }

    @Test
    fun settings() = home("settings", connected, waiting = 1)

    @Test
    fun noMac() = home("settings-empty-no-mac-paired", MacStatus.None)

    @Test
    fun connecting() = home("settings-loading-connecting-to-the-mac", MacStatus.Connecting(MAC))

    @Test
    fun offline() = home("settings-disconnected-mac-offline", MacStatus.Offline(MAC, LastSeen))

    @Test
    fun voiceMissing() = home(
        "settings-error-voice-language-missing",
        connected,
        voiceStatus("ja-JP", "en-US", VoiceOffer(ready = listOf("en-US"), downloadable = listOf("ja-JP")), phoneWords()),
        waiting = 1,
    )

    @Test
    fun largeFont() = home("settings-large-font", connected, fontScale = 2f)

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = home("settings-tablet", connected)

    @Test
    fun terminalText() = page("terminal-text", null) { TerminalTextScreen(TerminalText(), it, {}, {}) }

    @Test
    fun terminalTextLight() = page("terminal-text-in-light-colours", null) {
        TerminalTextScreen(TerminalText(16f, TerminalColours.Light, TerminalFont.RobotoMono), it, {}, {})
    }

    @Test
    fun keyRow() = page("key-row", null) { KeyRowScreen(KeyRow(), it, {}, {}) }

    @Test
    fun keyRowFull() = page("key-row-full", null) {
        KeyRowScreen(KeyRow(Key.entries.take(MostKeys), buzz = true), it, {}, {})
    }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun keyRowLandscape() = page("key-row-landscape", null) { KeyRowScreen(KeyRow(), it, {}, {}) }

    @Test
    fun keyHeld() {
        compose.show(theme == "dark") { MainFrame(null, 0, {}) { KeyRowScreen(KeyRow(), it, {}, {}) } }
        compose.onNodeWithContentDescription("Tab").performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(800)
        compose.onNodeWithContentDescription("Tab").performTouchInput { moveBy(Offset(30f, 24f)) }
        compose.mainClock.advanceTimeBy(100)
        capture("key-row-held-$theme")
    }

    @Test
    fun keySheet() = sheet("key-row-key", { compose.onNodeWithContentDescription("Tab").performClick() }) {
        KeyRowScreen(KeyRow(), it, {}, {})
    }

    @Test
    fun notificationChoices() = page("notification-choices", null) {
        NotificationChoicesScreen(NotificationChoices(), true, it, {}, {}, {})
    }

    @Test
    fun notificationsNotAllowed() = page("notification-choices-not-allowed", null) {
        NotificationChoicesScreen(NotificationChoices(), false, it, {}, {}, {})
    }

    @Test
    fun pairedMac() = page("paired-mac", null) { Mac(connected, info, it) }

    @Test
    fun pairedMacOffline() = page("paired-mac-offline", null) {
        Mac(MacStatus.Offline(MAC, LastSeen), info.copy(lastSeen = LastSeen), it)
    }

    @Test
    fun unpair() = sheet("unpair", { compose.onNodeWithText("Unpair this Mac").performClick() }) { Mac(connected, info, it) }

    @Test
    fun themeSheet() = sheet("settings-theme", {}) { ThemeSheet(ThemeChoice.System, {}, {}) }

    @Test
    fun oneMac() = sheet("settings-one-mac", {}) { OneMacSheet(MAC, {}, {}) }

    @Test
    fun voiceLanguage() = page("voice-language", null) {
        val offer = VoiceOffer(listOf("en-US", "en-GB", "vi-VN"), listOf("ja-JP", "de-DE"), listOf("fr-FR"))
        VoiceLanguageScreen("vi-VN", "en-US", offer, it, {}, {}, {})
    }

    @Test
    fun voiceLanguageUnknown() = page("voice-language-unknown", null) {
        VoiceLanguageScreen(null, "en-US", VoiceOffer(), it, {}, {}, {})
    }

    @Composable
    private fun Mac(status: MacStatus, info: MacInfo, bottom: Dp) =
        PairedMacScreen(MAC, info, status, PaneSize.FitPhone, Now, bottom, {}, {}, {})

    /** The clock runs by itself here: a sheet needs its window laid out before it slides in. */
    private fun sheet(name: String, open: () -> Unit, content: @Composable (Dp) -> Unit) {
        compose.show(theme == "dark") { MainFrame(null, 0, {}, content = content) }
        compose.mainClock.autoAdvance = true
        open()
        compose.waitForIdle()
        capture("$name-$theme")
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
