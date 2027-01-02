package dev.nyx.android.usage

import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L
private const val MINUTE = 60L
private const val HOUR = 60 * MINUTE
private const val DAY = 24 * HOUR

/** How long a window is, when it is over and how old the numbers are. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class UsageWordsTest {
    private val words by lazy { phoneWords() }

    private fun window(minutes: Int = 300, left: Long? = null, label: String? = null, seenAt: Long? = null) =
        UsageWindow(minutes, 41, left?.let { NOW + it }, label, seenAt)

    private fun resets(left: Long?) = window(left = left).resets(NOW, words)

    @Test
    fun `a window is called by its length, and after its model`() {
        val names = listOf(300 to null, 10_080 to null, 45 to null, 90 to null, 1_500 to null, 43_200 to null, 10_080 to "Opus", 300 to "Opus", 300 to " ")
            .map { (minutes, label) -> window(minutes, label = label).name(words) }
        assertEquals(listOf("5h", "7d", "45m", "1h 30m", "1d 1h", "30d", "Opus · 7d", "Opus · 5h", "5h"), names)
    }

    @Test
    fun `it says in how long a window is over`() {
        assertEquals("Resets in 1d 11h", resets(DAY + 11 * HOUR + 59 * MINUTE))
        assertEquals("Resets in 4d", resets(4 * DAY + 20 * MINUTE))
        assertEquals("Resets in 2h 5m", resets(2 * HOUR + 5 * MINUTE))
        assertEquals("Resets in 3h", resets(3 * HOUR))
        assertEquals("Resets in 59m", resets(HOUR - 1))
        assertEquals("Resets in less than a minute", resets(59))
        assertNull(resets(null))
    }

    @Test
    fun `a window that is over is unknown, and no time is negative`() {
        for (left in listOf(0L, -1L, -3 * DAY)) {
            val over = window(left = left, seenAt = NOW - 5 * DAY)
            assertEquals("?", over.percent(NOW, words))
            assertEquals("Begun anew, not known yet", over.resets(NOW, words))
            assertNull(over.age(NOW, words))
            assertEquals("5 h: not known", over.aloud(NOW, words))
        }
        assertEquals("41%", window(left = 1).percent(NOW, words))
        assertEquals("41%", window().percent(NOW, words))
    }

    @Test
    fun `one that is over is found, and its time can be left out`() {
        fun usage(vararg left: Long?) = Usage(listOf(ProgramUsage("codex"), ProgramUsage("claude", left.map { window(left = it) })))
        assertFalse(usage(5, null, HOUR).hasOver(NOW))
        assertTrue(usage(null, 5, 0).hasOver(NOW))
        assertEquals(usage(null, null, 5), usage(-3, null, 5).withoutPast(NOW))
    }

    @Test
    fun `it says how new the numbers are`() {
        fun updated(ago: Long) = ProgramUsage("claude", seenAt = NOW - ago).updated(NOW, words)
        assertEquals("Updated just now", updated(59))
        assertEquals("the clock of the Mac may be ahead", "Updated just now", updated(-5 * MINUTE))
        assertEquals("Updated 3 min ago", updated(3 * MINUTE + 9))
        assertEquals("Updated 2 h 5 min ago", updated(2 * HOUR + 5 * MINUTE))
        assertEquals("Updated 2 days ago", updated(2 * DAY + HOUR))
        assertNull(ProgramUsage("claude").updated(NOW, words))
        assertEquals("As it was 2 h ago", window(seenAt = NOW - 2 * HOUR).age(NOW, words))
        assertNull(window().age(NOW, words))
    }

    @Test
    fun `a plan begins with a capital, and lengths are read aloud as words`() {
        assertEquals("Max plan", ProgramUsage("claude", plan = "max").planName(words))
        assertNull(ProgramUsage("claude", plan = " ").planName(words))
        assertEquals("7 days: 41% used", window(10_080).aloud(NOW, words))
        assertEquals("Opus, 7 days: 41% used", window(10_080, label = "Opus").aloud(NOW, words))
    }
}
