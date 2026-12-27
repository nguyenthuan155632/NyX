package dev.nyx.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.core.net.toUri
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.pair.incomingPairLink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** Every way a pairing link comes in leads to the same question, and none past it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class PairLinkFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val link get() = container.sampleLink()

    @Before
    fun holdTheClock() {
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { link.show(FakeLink.Scene.EnterCode) }
        settle()
    }

    private fun settle(millis: Long = 500) {
        ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
        repeat(4) {
            compose.mainClock.advanceTimeBy(400)
            ShadowLooper.idleMainLooper(50, TimeUnit.MILLISECONDS)
        }
    }

    private fun asksThenPairs() {
        settle()
        compose.onNodeWithText("Pair with MacBook Pro?").assertExists()
        compose.onNodeWithText(FakeLink.ADDRESS).assertExists()
        settle(5_000)
        assertEquals("nothing happens without a tap", LinkState.Unpaired, link.state.value)
        // The one of the sheet; the page below has its own.
        compose.onAllNodesWithText("Pair").onLast().performClick()
        settle()
        settle(FakeLink.SEARCH_MS)
        assertEquals(LinkState.JustPaired("MacBook Pro"), link.state.value)
        assertNull(container.pairLink.value)
    }

    private fun receive(intent: Intent) = compose.runOnUiThread {
        intent.setClass(compose.activity, MainActivity::class.java)
        compose.activity.startActivity(intent)
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().callActivityOnNewIntent(compose.activity, intent)
    }

    @Test
    fun `a link that is opened`() {
        receive(Intent(Intent.ACTION_VIEW, LINK.toUri()))
        asksThenPairs()
    }

    @Test
    fun `a link that is shared, with words around it`() {
        receive(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "Here it is:\n$LINK\nBye"))
        asksThenPairs()
    }

    @Test
    fun `a link that is pasted`() {
        compose.activity.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("", LINK))
        compose.onNodeWithText("Paste link").performClick()
        asksThenPairs()
    }

    @Test
    fun `a link that is typed where the address goes`() {
        compose.onNodeWithContentDescription("Your Mac’s Tailscale name").performTextInput(LINK)
        asksThenPairs()
    }

    @Test
    fun `turning the link down leaves everything as it was`() {
        compose.runOnUiThread { link.show(FakeLink.Scene.NothingWaiting) }
        settle()
        val before = link.state.value
        receive(Intent(Intent.ACTION_VIEW, LINK.toUri()))
        settle()
        compose.onNodeWithText("It takes the place of MacBook Pro on this phone.").assertExists()
        compose.onNodeWithText("Cancel").performClick()
        settle()
        assertEquals(before, link.state.value)
        assertNull(container.pairLink.value)
    }

    @Test
    fun `a clipboard without a link says what to copy`() {
        compose.onNodeWithText("Paste link").performClick()
        settle()
        compose.onNodeWithText("This link can’t be used").assertExists()
        compose.onNodeWithText("Done").performClick()
        settle()
        assertEquals(LinkState.Unpaired, link.state.value)
    }

    @Test
    fun `a link that comes while the sheet of the last slides away is asked about too`() {
        receive(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "nothing in here"))
        settle()
        compose.onNodeWithText("Done").performClick()
        compose.mainClock.advanceTimeBy(60)
        receive(Intent(Intent.ACTION_VIEW, LINK.toUri()))
        asksThenPairs()
    }

    @Test
    fun `other intents are no links`() {
        assertNull(incomingPairLink(null))
        assertNull(incomingPairLink(Intent(Intent.ACTION_MAIN)))
        assertNull(incomingPairLink(Intent(Intent.ACTION_VIEW, "nyx://open/changes/1".toUri())))
        // From the list of recent apps the last one comes again.
        val old = Intent(Intent.ACTION_VIEW, LINK.toUri()).addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)
        assertNull(incomingPairLink(old))
    }

    private companion object {
        const val LINK = "nyx://pair?h=macbook-pro.tailnet.ts.net,100.64.0.12&p=47600&c=K7M4PQ&n=MacBook%20Pro"
    }
}
