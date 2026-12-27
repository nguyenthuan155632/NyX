package dev.nyx.android.pair

import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.NyxApplication
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.LinkState.Reason
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w412dp-h892dp-xhdpi")
class PairFlowTest {
    @get:Rule
    val compose = createComposeRule()

    private val tried = mutableListOf<String>()
    private var takes = true

    /** Refuses every code at once, so that the page never sees anything but the refusal. */
    private val link by lazy {
        object : NyxLink by ApplicationProvider.getApplicationContext<NyxApplication>().container.link {
            override val lastAddress = "studio.tail1234.ts.net"
            override fun pairAt(address: String, code: String): Boolean {
                tried += code
                return takes
            }
        }
    }

    private val code get() = compose.onNodeWithContentDescription("Pairing code, six characters")

    private fun send(typed: String) {
        code.performTextInput(typed)
        compose.onNodeWithText("Pair").performClick()
        compose.waitForIdle()
    }

    private fun open() = compose.setContent {
        NyxTheme(false) { PairFlow(link, LinkState.Unreachable(Reason.WrongCode)) }
    }

    @Test
    fun `the boxes are empty for the next code, however soon the last one was refused`() {
        open()
        send("WRONG2")
        compose.onNodeWithText("Pair").assertIsNotEnabled()
        send("K7MPQ2")
        assertEquals(listOf("WRONG2", "K7MPQ2"), tried)
    }

    @Test
    fun `the code stays when the address was no address`() {
        takes = false
        open()
        send("K7MPQ2")
        compose.onNodeWithText("Pair").performClick()
        assertEquals(listOf("K7MPQ2", "K7MPQ2"), tried)
    }
}
