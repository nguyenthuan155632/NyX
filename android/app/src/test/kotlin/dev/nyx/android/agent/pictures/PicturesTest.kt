package dev.nyx.android.agent.pictures

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentJson
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.fake.FakePictures
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class PicturesTest {
    private val shot = Shot("i", PictureRef("i:0", width = 1600, height = 1000))

    @Test
    fun `a picture is read once and then kept`() = runTest {
        var reads = 0
        val store = PictureStore(StandardTestDispatcher(testScheduler)) { _, _, side ->
            reads++
            Loaded.Ready(FakePictures.read(shot.ref, side))
        }
        assertNull(store.kept(shot))
        val first = (store.load(shot, 300) as Loaded.Ready).value
        assertEquals(512, first.width)
        assertEquals(first, (store.load(shot, 500) as Loaded.Ready).value)
        assertEquals(first, store.kept(shot))
        assertEquals(1, reads)
        store.load(shot, 900)
        assertEquals(2, reads)
        assertEquals(1024, store.kept(shot)?.width)
    }

    @Test
    fun `three are read at a time, and what is no picture failed`() = runTest {
        val gate = CompletableDeferred<Unit>()
        var going = 0
        val store = PictureStore(StandardTestDispatcher(testScheduler)) { _, _, _ ->
            going++
            gate.await()
            Loaded.Ready(PictureData(byteArrayOf(1, 2, 3), "image/png"))
        }
        val jobs = List(5) { launch { assertTrue(store.load(shot.copy(item = "$it"), 300) is Loaded.Failed) } }
        runCurrent()
        assertEquals(3, going)
        gate.complete(Unit)
        jobs.forEach { it.join() }
        assertEquals(5, going)
    }

    @Test
    fun `a large picture is made smaller while it is decoded, never below what is shown`() {
        assertEquals(1, sampleFor(1000, 800, 512))
        assertEquals(4, sampleFor(4096, 100, 1024))
        assertEquals(2, sampleFor(4095, 100, 1024))
    }

    private val view = Size(1000f, 2000f)
    private val picture = fitted(2f, view)

    @Test
    fun `what is under the fingers stays there`() {
        assertEquals(Size(1000f, 500f), picture)
        val zoom = Zoom().by(2f, Offset(100f, 0f), Offset.Zero, picture, view)
        assertEquals(Zoom(2f, Offset(-100f, 0f)), zoom)
    }

    @Test
    fun `a picture is never smaller than the view nor pulled out of it`() {
        assertEquals(Zoom(), Zoom().by(0.5f, Offset.Zero, Offset(50f, 50f), picture, view))
        assertEquals(500f, Zoom(2f).by(1f, Offset.Zero, Offset(9_000f, 0f), picture, view).moved.x)
        assertEquals(Zoom.MOST, Zoom(5f).by(9f, Offset.Zero, Offset.Zero, picture, view).scale)
    }

    @Test
    fun `a double tap comes closer and goes back`() {
        val near = Zoom().toggled(Offset.Zero, picture, view)
        assertEquals(Zoom.DOUBLE_TAP, near.scale)
        assertEquals(Zoom(), near.toggled(Offset.Zero, picture, view))
    }

    @Test
    fun `the Mac says which pictures there are`() {
        val item = AgentJson.decodeFromString<AgentItem>(
            """{"type":"prompt","id":"1","text":"","pictures":[{"id":"1:0","title":"a.png","source":"Prompt","width":16,"height":10},{"id":"1:1","source":"Hologram"}]}""",
        ) as AgentItem.Prompt
        assertEquals(listOf(PictureRef("1:0", "a.png", PictureRef.Source.Prompt, 16, 10), PictureRef("1:1")), item.pictures)
    }
}
