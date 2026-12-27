package dev.nyx.android.main

import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FastDisplayTest {
    private val asked = mutableListOf<Boolean>()
    private val display = FastDisplay { asked += it }

    private fun pass(millis: Long) = ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)

    @Test
    fun `it is fast from the first touch until all has come to rest`() {
        display.isOn = true
        assertEquals("nothing moves yet", emptyList<Boolean>(), asked)
        display.touched()
        pass(3_000)
        display.touched()
        pass(3_000)
        assertEquals(listOf(true), asked)
        pass(1_100)
        assertEquals(listOf(true, false), asked)
        display.touched()
        assertEquals(listOf(true, false, true), asked)
    }

    @Test
    fun `turned off it asks for nothing, and at once`() {
        display.touched()
        assertEquals(emptyList<Boolean>(), asked)
        display.isOn = true
        display.touched()
        display.isOn = false
        assertEquals(listOf(true, false), asked)
        display.touched()
        pass(10_000)
        assertEquals(2, asked.size)
    }

    private fun mode(id: Int, rate: Float, width: Int = 1260) = DisplayRate(id, width, 2800, rate)

    @Test
    fun `the fastest mode is asked for`() {
        val modes = listOf(mode(1, 120f), mode(2, 144f), mode(3, 90f), mode(4, 60f))
        assertEquals(2, fastestMode(modes, now = modes[3])?.id)
    }

    @Test
    fun `the resolution stays`() {
        val modes = listOf(mode(1, 60f), mode(2, 90f), mode(3, 144f, width = 1080))
        assertEquals(2, fastestMode(modes, now = modes[0])?.id)
    }

    @Test
    fun `a display of one rate is left alone`() = assertNull(fastestMode(listOf(mode(1, 60f)), now = mode(1, 60f)))
}
