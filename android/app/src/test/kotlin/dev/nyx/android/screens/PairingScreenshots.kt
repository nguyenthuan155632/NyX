package dev.nyx.android.screens

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import dev.nyx.android.pair.AddressScreen
import dev.nyx.android.pair.CheckingScreen
import dev.nyx.android.pair.CodeEntry
import dev.nyx.android.pair.EnterCodeScreen
import dev.nyx.android.pair.NoMacScreen
import dev.nyx.android.pair.NoNetworkScreen
import dev.nyx.android.pair.NotAnsweringScreen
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
    fun enterTheCode() = picture("pair-enter-the-code") { EnterCodeScreen(CodeEntry("K7M"), {}, {}, {}) }

    @Test
    fun codeComplete() = picture("pair-code-complete") { EnterCodeScreen(CodeEntry("K7M4PQ"), {}, {}, {}) }

    @Test
    fun scanTheCode() = picture("pair-scan-the-code") {
        ScanScreen(CameraAccess.Granted, {}, {}, {}) { MacScreen() }
    }

    @Test
    fun cameraDenied() = picture("pair-camera-denied") { ScanScreen(CameraAccess.Denied, {}, {}, {}) {} }

    @Test
    fun lookingForTheMac() = picture("pair-looking-for-the-mac") { SearchingScreen {} }

    @Test
    fun paired() = picture("pair-paired") { PairedScreen("MacBook Pro", {}, {}) }

    @Test
    fun macNotReachable() = picture("pair-mac-not-reachable") { NotAnsweringScreen({}, {}, {}, {}) }

    @Test
    fun noMacPaired() = picture("pairing-empty-no-mac-paired") { NoMacScreen {} }

    @Test
    fun checkingTheCode() = picture("pairing-loading-checking-the-code") { CheckingScreen("K7M4PQ") }

    @Test
    fun wrongCode() = picture("pairing-error-wrong-code") {
        EnterCodeScreen(CodeEntry(""), {}, {}, {}, Refusal(triesLeft = 3))
    }

    @Test
    fun noNetwork() = picture("pairing-disconnected-phone-has-no-network") { NoNetworkScreen({}, {}) }

    @Test
    fun address() = picture("pair-address") { AddressScreen("", {}, CodeEntry("K7"), {}, {}, {}) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = picture("pair-mac-not-reachable-landscape") { NotAnsweringScreen({}, {}, {}, {}) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun codeLandscape() = picture("pair-enter-the-code-landscape") { EnterCodeScreen(CodeEntry("K7M"), {}, {}, {}) }

    @Test
    @Config(qualifiers = TABLET)
    fun tablet() = picture("pair-enter-the-code-tablet") { EnterCodeScreen(CodeEntry("K7M"), {}, {}, {}) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
