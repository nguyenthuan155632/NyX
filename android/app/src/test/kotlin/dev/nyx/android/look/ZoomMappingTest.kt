package dev.nyx.android.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import dev.nyx.android.agent.pictures.Zoom
import dev.nyx.android.agent.pictures.fitted
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** From a finger on the glass to a place on the page, and to how far the page scrolls. */
class ZoomMappingTest {
    private val view = Size(1000f, 2000f)

    /** A landscape picture in an upright view: 1000 by 500, with 750 free above it and below. */
    private val picture = fitted(2f, view)

    private fun assertPlace(x: Float, y: Float, place: Offset?) {
        assertNotNull(place)
        assertEquals(x, place!!.x, 0.001f)
        assertEquals(y, place.y, 0.001f)
    }

    @Test
    fun `at its own size a tap is where it is on the picture`() {
        assertPlace(0.5f, 0.5f, Zoom().placeOf(Offset(500f, 1000f), picture, view))
        assertPlace(0f, 0f, Zoom().placeOf(Offset(0f, 750f), picture, view))
        assertPlace(1f, 1f, Zoom().placeOf(Offset(1000f, 1250f), picture, view))
        assertPlace(0.25f, 0.8f, Zoom().placeOf(Offset(250f, 1150f), picture, view))
    }

    @Test
    fun `beside the picture is no place`() {
        assertNull(Zoom().placeOf(Offset(500f, 749f), picture, view))
        assertNull(Zoom().placeOf(Offset(500f, 1251f), picture, view))
    }

    @Test
    fun `what was double tapped stays under the finger`() {
        val at = Offset(200f, 900f)
        val before = Zoom().placeOf(at, picture, view)!!
        val zoom = Zoom().toggled(at - Offset(500f, 1000f), picture, view)
        assertEquals(Zoom.DOUBLE_TAP, zoom.scale)
        // Up and down it stays in the middle: enlarged it is still lower than the view.
        assertEquals(before.x, zoom.placeOf(at, picture, view)!!.x, 0.001f)
    }

    @Test
    fun `there and back is the same place`() {
        val zoom = Zoom(3f, Offset(-400f, 0f))
        val at = Offset(610f, 1100f)
        val back = zoom.viewOf(zoom.placeOf(at, picture, view)!!, picture, view)
        assertEquals(at.x, back.x, 0.01f)
        assertEquals(at.y, back.y, 0.01f)
    }

    @Test
    fun `only what goes past the edge is left for the page`() {
        assertEquals("nothing can move at its own size", Offset(10f, -40f), Zoom().beyond(Offset(10f, -40f), picture, view))
        // Three times as wide as the view, so 1000 to each side.
        val zoom = Zoom(3f, Offset(-900f, 0f))
        assertEquals(Offset(0f, 0f), zoom.beyond(Offset(-100f, 0f), picture, view))
        assertEquals(Offset(-50f, 0f), zoom.beyond(Offset(-150f, 0f), picture, view))
        assertEquals(Offset(0f, 0f), zoom.beyond(Offset(500f, 0f), picture, view))
    }
}
