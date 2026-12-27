package dev.nyx.android.design

import org.junit.Assert.assertEquals
import org.junit.Test

class WindowShapeTest {
    @Test
    fun `every device of the design gets its arrangement`() {
        assertEquals(WindowShape.Phone, WindowShape.of(412f, 892f))
        assertEquals(WindowShape.Low, WindowShape.of(892f, 412f))
        assertEquals(WindowShape.TwoPane, WindowShape.of(904f, 840f))
        assertEquals(WindowShape.Large, WindowShape.of(1280f, 800f))
    }

    @Test
    fun `the sizes between them do too`() {
        assertEquals(WindowShape.Medium, WindowShape.of(700f, 900f))
        assertEquals("a small part of a split screen", WindowShape.Phone, WindowShape.of(412f, 400f))
        assertEquals("a tablet turned upright", WindowShape.Medium, WindowShape.of(800f, 1280f))
        assertEquals(WindowShape.TwoPane, WindowShape.of(1199f, 800f))
    }
}
