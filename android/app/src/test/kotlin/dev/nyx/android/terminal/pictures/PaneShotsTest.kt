package dev.nyx.android.terminal.pictures

import android.graphics.Bitmap
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.TermShot
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class PaneShotsTest {
    private class View : InView {
        /** What is in view, and how large. */
        var sides by mutableStateOf(emptyMap<String, Int>())
        var revision by mutableStateOf(1L)
        override var ids by mutableStateOf(emptySet<String>())
        override fun first(missing: (String, Int) -> Boolean) = sides.entries.firstOrNull { missing(it.key, it.value) }?.key
        override fun side(id: String) = sides[id] ?: 0
        override fun listed(id: String) = revision.takeIf { id in ids }

        fun show(vararg now: Pair<String, Int>) {
            sides = now.toMap()
            ids = ids + sides.keys
        }
    }

    private val view = View()
    private val asked = mutableListOf<Pair<String, Int>>()
    private var answer: suspend (Int) -> TermShot = { png(it) }

    private fun png(side: Int): TermShot {
        val out = ByteArrayOutputStream()
        Bitmap.createBitmap(side, side / 2, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, out)
        return TermShot.Ready(PictureData(out.toByteArray(), "image/png"))
    }

    private fun TestScope.shots(memory: ShotMemory = ShotMemory()) = PaneShots(memory, StandardTestDispatcher(testScheduler), { currentTime }) { id, side ->
        asked += id to side
        answer(side)
    }

    private fun TestScope.pass(ms: Long = 1_000) {
        // In small steps: what is done in one is only noticed after it.
        repeat((ms / 10).toInt()) {
            Snapshot.sendApplyNotifications()
            advanceTimeBy(10)
            runCurrent()
        }
    }

    @Test
    fun `what comes into view is read once, two at a time`() = runTest {
        val shots = shots()
        val gate = CompletableDeferred<Unit>()
        answer = { gate.await(); png(it) }
        backgroundScope.launch { shots.follow(view) }
        view.show("a" to 256, "b" to 256, "c" to 128)
        pass()
        assertEquals(listOf("a" to 256, "b" to 256), asked)
        assertNull(shots.bitmap("a"))
        gate.complete(Unit)
        pass()
        assertEquals("c" to 128, asked.last())
        assertEquals(128, shots.bitmap("c")?.width)
        pass(20_000)
        assertEquals(3, asked.size)
    }

    @Test
    fun `what only flies by is not read`() = runTest {
        val shots = shots()
        backgroundScope.launch { shots.follow(view) }
        repeat(20) {
            view.show("fly $it" to 256)
            pass(30)
        }
        view.show("last" to 256)
        pass()
        assertEquals(listOf("last" to 256), asked)
    }

    @Test
    fun `it is read again only when it became much larger, and once the fingers rest`() = runTest {
        val shots = shots()
        backgroundScope.launch { shots.follow(view) }
        view.show("a" to 256)
        pass()
        view.show("a" to 320)
        pass()
        assertEquals("a little is stretched", 1, asked.size)
        for (side in 384..960 step 64) {
            view.show("a" to side)
            pass(50)
        }
        assertNotNull("the small one stays meanwhile", shots.bitmap("a"))
        pass()
        assertEquals(listOf("a" to 256, "a" to 960), asked)
        view.show("a" to 128)
        pass()
        assertEquals("smaller is at hand", 2, asked.size)
        assertEquals(960, shots.bitmap("a")?.width)
    }

    @Test
    fun `one that fails is tried a few times, and again when the Mac is back`() = runTest {
        val shots = shots()
        answer = { TermShot.Failed("busy") }
        val following = launch { shots.follow(view) }
        view.show("a" to 256)
        pass(300)
        assertEquals(1, asked.size)
        assertTrue(shots.failed("a"))
        pass(120_000)
        assertEquals(PaneShots.MOST_TRIES, asked.size)
        following.cancelAndJoin()
        answer = { png(it) }
        backgroundScope.launch { shots.follow(view) }
        pass()
        assertEquals(PaneShots.MOST_TRIES + 1, asked.size)
        assertFalse(shots.failed("a"))
    }

    @Test
    fun `one that is gone is not asked for until a new screen has it`() = runTest {
        val shots = shots()
        answer = { TermShot.Failed("gone", gone = true) }
        backgroundScope.launch { shots.follow(view) }
        view.show("a" to 256)
        pass(120_000)
        assertEquals(1, asked.size)
        answer = { png(it) }
        view.revision++
        pass()
        assertEquals(2, asked.size)
        assertNotNull(shots.bitmap("a"))
    }

    @Test
    fun `another pane and another session have what was read`() = runTest {
        val memory = ShotMemory()
        val first = launch { shots(memory).follow(view) }
        view.show("a" to 256)
        pass()
        first.cancelAndJoin()
        val other = shots(memory)
        backgroundScope.launch { other.follow(view) }
        pass()
        assertEquals(1, asked.size)
        assertNotNull(other.bitmap("a"))
    }

    @Test
    fun `pictures that left the terminal are dropped, but not while all is drawn anew`() = runTest {
        val shots = shots()
        backgroundScope.launch { shots.follow(view) }
        view.show("a" to 256, "b" to 256)
        pass()
        view.show()
        view.ids = emptySet()
        pass(200)
        view.show("a" to 256)
        pass(15_000)
        assertEquals(2, asked.size)
        assertNotNull(shots.bitmap("a"))
        assertNull(shots.bitmap("b"))
    }

    @Test
    fun `there is an end to what is kept, and what has no room is not read over and over`() = runTest {
        // Room for one of 256 by 128.
        val shots = shots(ShotMemory(bytes = 256 * 128 * 4 + 100))
        backgroundScope.launch { shots.follow(view) }
        view.show("a" to 256, "b" to 256)
        pass(5_000)
        assertEquals(2, asked.size)
        assertEquals("the last one is there", 1, listOf("a", "b").count { shots.bitmap(it) != null })
    }
}
