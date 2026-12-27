package dev.nyx.android.look

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.core.graphics.createBitmap
import androidx.lifecycle.ViewModelStore
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookKey
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.Untyped
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.ByteArrayOutputStream

/** When a target is watched, when it is let go, and what becomes of a touch. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LookModelTest {
    private val main = StandardTestDispatcher()
    private val page = LookTarget(LookTarget.Kind.Pane, 7)
    private val mac = Mac()

    private class Mac : LookLink {
        val news = MutableSharedFlow<LookNews>()
        var watching = 0
        val every = mutableListOf<Long>()
        var shots = 0
        var agains = 0
        val acts = mutableListOf<LookAct>()
        var answer: Result<Unit> = Result.success(Unit)
        var shot: Result<LookShot> = Result.success(picture())
        var takesMs = 100L

        override suspend fun targets(): Result<List<LookOffer>> = Result.success(emptyList())
        override suspend fun shot(target: LookTarget, maxSide: Int): Result<LookShot> {
            shots++
            delay(takesMs)
            return shot
        }

        override fun watch(target: LookTarget, maxSide: Int, everyMs: Long): Flow<LookNews> = flow {
            watching++
            every += everyMs
            try {
                emitAll(news)
            } finally {
                watching--
            }
        }

        override fun again(target: LookTarget) {
            agains++
        }

        override suspend fun act(target: LookTarget, act: LookAct): Result<Unit> {
            acts += act
            delay(50)
            return answer
        }

        override val notes: StateFlow<List<PhoneNote>> = MutableStateFlow(emptyList())
        override suspend fun notePicture(note: Long, maxSide: Int): Loaded<PictureData> = Loaded.Loading
        override suspend fun clearNotes() = Result.success(Unit)
    }

    @Before
    fun setMain() = Dispatchers.setMain(main)

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun test(everyMs: Long? = 2_000, body: suspend TestScope.(LookModel) -> Unit) = runTest(main) {
        val model = LookModel(mac, page, main, now = { testScheduler.currentTime })
        val looking = launch { model.look(everyMs) }
        runCurrent()
        body(model)
        looking.cancel()
        runCurrent()
        assertEquals("nothing is watched once nobody looks", 0, mac.watching)
        assertFalse(model.state.value.live)
        // The model waits for acts for as long as it lives.
        model.close()
    }

    /** As the end of its screen does. */
    private fun LookModel.close() = ViewModelStore().apply { put("model", this@close) }.clear()

    private fun TestScope.pass(ms: Long) {
        advanceTimeBy(ms)
        runCurrent()
    }

    @Test
    fun `a picture that comes is shown with its time`() = test { model ->
        assertEquals(listOf(2_000L), mac.every)
        assertTrue(model.state.value.loading)
        pass(300)
        mac.news.emit(LookNews.Shot(picture()))
        runCurrent()
        val state = model.state.value
        assertNotNull(state.picture)
        assertEquals(300L, state.at)
        assertFalse(state.loading)
        assertTrue(state.live)
    }

    @Test
    fun `it stops after five minutes without a touch, and goes on with one`() = test { model ->
        pass(LookModel.PAUSE_MS - 1_000)
        assertEquals(1, mac.watching)
        model.touched()
        pass(LookModel.PAUSE_MS - 1_000)
        assertEquals("a touch puts it off", 1, mac.watching)
        pass(2_000)
        assertEquals(0, mac.watching)
        assertTrue(model.state.value.paused)
        model.resume()
        runCurrent()
        assertEquals(1, mac.watching)
        assertFalse(model.state.value.paused)
        pass(LookModel.PAUSE_MS + 1_000)
        assertEquals("and it stops again", 0, mac.watching)
    }

    @Test
    fun `without an interval there is a picture only when it is asked for`() = test(everyMs = null) { model ->
        pass(200)
        assertEquals(0, mac.watching)
        assertEquals("one to begin with", 1, mac.shots)
        pass(LookModel.PAUSE_MS * 2)
        assertEquals(1, mac.shots)
        assertFalse(model.state.value.paused)
        model.refresh()
        model.refresh()
        pass(200)
        assertEquals("one under way is enough", 2, mac.shots)
        model.tap(Offset(0.5f, 0.5f))
        pass(LookModel.ACTED_MS + 300)
        assertEquals("what was done is seen", 3, mac.shots)
    }

    @Test
    fun `the words of the Mac are shown until there is a picture`() = test { model ->
        mac.news.emit(LookNews.Refused("NyX needs Screen Recording permission on this Mac."))
        runCurrent()
        assertEquals("NyX needs Screen Recording permission on this Mac.", model.state.value.refused)
        model.refresh()
        pass(200)
        assertEquals("a refused watch is asked for once more", 1, mac.agains)
        assertNull(model.state.value.refused)
        assertNotNull(model.state.value.picture)
        mac.news.emit(LookNews.Lost)
        runCurrent()
        assertTrue(model.state.value.lost)
        assertNotNull("the last one stays in view", model.state.value.picture)
    }

    @Test
    fun `refresh says that nothing has changed, or shows what has`() = test { model ->
        mac.news.emit(LookNews.Shot(picture()))
        runCurrent()
        val first = model.state.value
        pass(5_000)
        model.refresh()
        assertEquals("the tap is seen at once", Check.Asking, model.state.value.check)
        pass(LookModel.MARK_MS)
        assertEquals(1, mac.shots)
        assertEquals(Check.Same(testScheduler.currentTime), model.state.value.check)
        assertEquals("it is as old as before", first.at, model.state.value.at)

        mac.shot = Result.success(picture(width = 30))
        model.refresh()
        pass(LookModel.MARK_MS)
        assertEquals(Check.Changed(testScheduler.currentTime), model.state.value.check)
        assertEquals(30, model.state.value.picture?.width)
    }

    @Test
    fun `what the watch brings meanwhile is a change too`() = test { model ->
        mac.news.emit(LookNews.Shot(picture()))
        runCurrent()
        mac.shot = Result.success(picture(width = 30))
        model.refresh()
        mac.news.emit(LookNews.Shot(picture(width = 30)))
        pass(LookModel.MARK_MS)
        assertEquals(Check.Changed(testScheduler.currentTime), model.state.value.check)
    }

    @Test
    fun `refresh is heard right after a touch on the page`() = test { model ->
        model.tap(Offset(0.5f, 0.5f))
        pass(100)
        assertTrue("the page may still answer", model.state.value.loading)
        model.refresh()
        pass(LookModel.MARK_MS)
        assertEquals(1, mac.shots)
    }

    @Test
    fun `a refresh that fails says why and leaves the picture`() = test { model ->
        mac.news.emit(LookNews.Shot(picture()))
        runCurrent()
        mac.shot = Result.failure(IllegalStateException("The page is private."))
        model.refresh()
        pass(LookModel.MARK_MS)
        assertEquals(Check.Failed(testScheduler.currentTime, "The page is private."), model.state.value.check)
        assertNotNull(model.state.value.picture)
        assertNull(model.state.value.refused)

        mac.takesMs = LookModel.CHECK_MS * 2
        model.refresh()
        pass(LookModel.CHECK_MS)
        assertEquals(Check.Failed(testScheduler.currentTime, null), model.state.value.check)
        model.forgetNotDone()
        assertNull(model.state.value.check)
    }

    @Test
    fun `refresh ends the pause`() = test { model ->
        pass(LookModel.PAUSE_MS + 1_000)
        assertTrue(model.state.value.paused)
        model.refresh()
        runCurrent()
        assertFalse(model.state.value.paused)
        assertEquals(1, mac.watching)
    }

    @Test
    fun `scrolling goes together while the Mac is busy, in order with the rest`() = test { model ->
        model.act(LookAct.Scroll(0f, 0.25f))
        runCurrent()
        repeat(3) { model.act(LookAct.Scroll(0f, 0.25f)) }
        model.tap(Offset(0.1f, 0.2f))
        model.act(LookAct.Text("a"))
        pass(1_000)
        assertEquals(
            listOf(LookAct.Scroll(0f, 0.25f), LookAct.Scroll(0f, 0.75f), LookAct.Tap(0.1f, 0.2f), LookAct.Text("a")),
            mac.acts,
        )
    }

    @Test
    fun `after one that failed the rest is not done`() = test { model ->
        mac.answer = Result.failure(IllegalStateException("This page is private."))
        model.tap(Offset(0.1f, 0.2f))
        model.act(LookAct.Text("a"))
        pass(1_000)
        assertEquals(1, mac.acts.size)
        assertEquals("This page is private.", model.state.value.notDone)
        assertEquals("a", model.state.value.untyped)
        model.act(LookAct.Text("b"))
        model.act(LookAct.Press(LookKey.Enter))
        model.act(LookAct.Text("c"))
        pass(1_000)
        assertEquals("nothing comes after what was not done", 2, mac.acts.size)
        assertEquals("a b c", model.state.value.untyped)
        model.takeUntyped()
        assertNull(model.state.value.untyped)
        mac.answer = Result.failure(Untyped("The page is gone.", rest = "ending"))
        model.act(LookAct.Text("beginning and ending"))
        pass(1_000)
        assertEquals("ending", model.state.value.untyped)
        model.takeUntyped()
        mac.answer = Result.success(Unit)
        model.tap(Offset(0.1f, 0.2f))
        pass(1_000)
        assertNull(model.state.value.notDone)
        assertTrue("the page may answer with a new picture", model.state.value.loading)
        pass(3_000)
        assertFalse(model.state.value.loading)
    }

    private companion object {
        fun picture(width: Int = 20): LookShot {
            val out = ByteArrayOutputStream()
            createBitmap(width, 10).compress(Bitmap.CompressFormat.PNG, 100, out)
            return LookShot(PictureData(out.toByteArray(), "image/png"), width, 10)
        }
    }
}
