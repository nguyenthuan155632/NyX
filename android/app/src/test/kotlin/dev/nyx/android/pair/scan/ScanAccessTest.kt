package dev.nyx.android.pair.scan

import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityOptionsCompat
import dev.nyx.android.design.NyxTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** Asking for the camera, and what stands there without it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w320dp-h711dp-xxhdpi")
class ScanAccessTest {
    @get:Rule
    val compose = createComposeRule()

    private val asked = mutableListOf<Int>()
    private val system = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
                asked += requestCode
            }
        }
    }

    private fun show(): StateRestorationTester {
        val tester = StateRestorationTester(compose)
        tester.setContent {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides system) {
                NyxTheme(false) { ScanRoute(onCode = {}, onTypeInstead = {}) }
            }
        }
        compose.waitForIdle()
        return tester
    }

    private fun refuse() {
        compose.runOnIdle { system.activityResultRegistry.dispatchResult(asked.last(), false) }
        compose.waitForIdle()
    }

    @Test
    fun `a turn of the phone does not ask again for the camera that was refused`() {
        val phone = show()
        assertEquals(1, asked.size)
        refuse()
        phone.emulateSavedInstanceStateRestore()
        compose.onNodeWithText("The camera is off for NyX").assertExists()
        assertEquals(1, asked.size)
        compose.onNodeWithText("Allow the camera").performClick()
        assertEquals("the button still asks", 2, asked.size)
    }

    @Test
    fun `a turn while the question is open waits for its answer`() {
        val phone = show()
        phone.emulateSavedInstanceStateRestore()
        compose.waitForIdle()
        assertEquals(1, asked.size)
        refuse()
        compose.onNodeWithText("The camera is off for NyX").assertExists()
    }

    @Test
    fun `the button to allow the camera keeps its height with a very large font`() {
        RuntimeEnvironment.setFontScale(2f)
        show()
        refuse()
        compose.onNodeWithText("Allow the camera").performScrollTo().assertHeightIsAtLeast(24.dp)
    }
}
