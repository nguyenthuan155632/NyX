package dev.nyx.android.screens

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import dev.nyx.android.link.LinkReading
import dev.nyx.android.pair.CheckingScreen
import dev.nyx.android.pair.CodeEntry
import dev.nyx.android.pair.EnterCodeScreen
import dev.nyx.android.pair.NoMacScreen
import dev.nyx.android.pair.NoNetworkScreen
import dev.nyx.android.pair.NotAnsweringScreen
import dev.nyx.android.pair.OtherVersionScreen
import dev.nyx.android.pair.PairLinkSheet
import dev.nyx.android.pair.PairedScreen
import dev.nyx.android.pair.Refusal
import dev.nyx.android.pair.SearchingScreen
import dev.nyx.android.pair.scan.CameraAccess
import dev.nyx.android.pair.scan.ScanScreen
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** The pictures carry the names of the files in design/android. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class PairingScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(name: String, content: @Composable () -> Unit) {
        compose.show(dark = theme == "dark", content = content)
        capture("$name-$theme")
    }

    @Test
    fun enterTheCode() = picture("pair-enter-the-code") { EnterCodeScreen(ADDRESS, {}, CodeEntry("K7M"), {}, {}, {}, {}) }

    @Test
    fun codeComplete() = picture("pair-code-complete") { EnterCodeScreen(ADDRESS, {}, CodeEntry("K7M4PQ"), {}, {}, {}, {}) }

    @Test
    fun tooManyTries() = picture("pair-too-many-tries") {
        EnterCodeScreen(ADDRESS, {}, CodeEntry(), {}, {}, {}, {}, Refusal(null, blocked = true))
    }

    @Test
    fun scanTheCode() = picture("pair-scan-the-code") {
        ScanScreen(CameraAccess.Granted, {}, {}, {}) { MacScreen() }
    }

    @Test
    fun cameraDenied() = picture("pair-camera-denied") { ScanScreen(CameraAccess.Denied, {}, {}, {}) {} }

    @Test
    fun lookingForTheMac() = picture("pair-looking-for-the-mac") { SearchingScreen(ADDRESS) {} }

    @Test
    fun paired() = picture("pair-paired") { PairedScreen("MacBook Pro", {}, {}) }

    @Test
    fun macNotReachable() = picture("pair-mac-not-reachable") { NotAnsweringScreen({}, {}, {}) }

    @Test
    fun noMacPaired() = picture("pairing-empty-no-mac-paired") { NoMacScreen {} }

    @Test
    fun checkingTheCode() = picture("pairing-loading-checking-the-code") { CheckingScreen("K7M4PQ") }

    @Test
    fun wrongCode() = picture("pairing-error-wrong-code") {
        EnterCodeScreen(ADDRESS, {}, CodeEntry(""), {}, {}, {}, {}, Refusal(triesLeft = 3))
    }

    @Test
    fun noNetwork() = picture("pairing-disconnected-phone-has-no-network") { NoNetworkScreen({}, {}) }

    @Test
    fun theFirstTime() = picture("pair-first-time") { EnterCodeScreen("", {}, CodeEntry(), {}, {}, {}, {}) }

    @Test
    fun tailscaleOff() = picture("pair-tailscale-off") { NotAnsweringScreen({}, {}, {}, tailscaleOff = true) }

    @Test
    fun otherVersion() = picture("pair-other-version") { OtherVersionScreen({}, {}) }

    @Test
    fun aLink() {
        compose.show(dark = theme == "dark") {
            EnterCodeScreen("", {}, CodeEntry(), {}, {}, {}, {})
            PairLinkSheet(LinkReading.Offer("Studio", ADDRESS), paired = "MacBook Pro", {}, {})
        }
        compose.settle()
        capture("pair-link-$theme")
    }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = picture("pair-mac-not-reachable-landscape") { NotAnsweringScreen({}, {}, {}) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun codeLandscape() = picture("pair-enter-the-code-landscape") { EnterCodeScreen(ADDRESS, {}, CodeEntry("K7M"), {}, {}, {}, {}) }

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = picture("pair-enter-the-code-tablet") { EnterCodeScreen(ADDRESS, {}, CodeEntry("K7M"), {}, {}, {}, {}) }

    companion object {
        private const val ADDRESS = "my-mac.tailnet.ts.net"

        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
