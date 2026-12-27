package dev.nyx.android.look

import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.LookTarget.Kind
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.link.with
import dev.nyx.android.words.ResourceWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.time.Instant
import java.time.ZoneOffset

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LookPlacesTest {
    private val words = ResourceWords(ApplicationProvider.getApplicationContext<android.content.Context>().resources)
    private val workspace = SampleWorkspace.quiet(1_800_000_000)
    private val page = LookTarget(Kind.Pane, SampleWorkspace.WEB_PAGE)

    @Test
    fun `from a tab with a page it is that page, else the window`() {
        assertEquals(page, workspace.lookFrom(window = 1, tab = 2))
        assertEquals(LookTarget(Kind.Window, 1), workspace.lookFrom(window = 1, tab = 1))
        assertEquals(LookTarget(Kind.Window, 9), null.lookFrom(window = 9, tab = 1))
    }

    @Test
    fun `targets are grouped, pages first, and an empty group is left out`() {
        val offers = listOf(
            LookOffer(LookTarget(Kind.Screen, 1), "Built-in"),
            LookOffer(LookTarget(Kind.Pane, 8), "shell"),
            LookOffer(page, "Shop", isWeb = true),
        )
        assertEquals(listOf("Shop", "Built-in", "shell"), lookGroups(offers).flatMap { it.offers }.map { it.name })
        assertEquals(3, lookGroups(offers).size)
    }

    @Test
    fun `it has a name before the Mac said what there is`() {
        assertEquals("Checkout", lookName(page, null, workspace, words))
        assertEquals("Window 2", lookName(LookTarget(Kind.Window, 2), null, workspace, words))
        assertEquals("Screen", lookName(LookTarget(Kind.Screen, 2), null, workspace, words))
        assertEquals("Cart", lookName(page, LookOffer(page, "Cart", isWeb = true), null, words))
        assertTrue(isPage(page, null, workspace))
        assertFalse(isPage(LookTarget(Kind.Pane, 22), null, workspace))
        assertFalse(isPage(LookTarget(Kind.Window, 1), null, workspace))
        assertEquals("In the tab web", lookNote(LookOffer(page, "Cart", isWeb = true), workspace, words))
        val there = LookOffer(page, "Cart", isWeb = true, address = "http://localhost:5173/cart?token=1")
        assertEquals("localhost:5173/cart", lookNote(there, workspace, words))
        val tabs = workspace.windows.first().tabs.size
        assertEquals("Window 1 · $tabs tabs", lookNote(LookOffer(LookTarget(Kind.Window, 1), "api-server"), workspace, words))
        assertNull(lookNote(LookOffer(LookTarget(Kind.Screen, 1), "Built-in"), workspace, words))
    }

    @Test
    fun `a page has the name of where it is now, not of where it was when the list was read`() {
        assertEquals("Checkout", lookName(page, LookOffer(page, "Cart", isWeb = true), workspace, words))
    }

    @Test
    fun `the line says how old the picture is, or that it is still right`() {
        val live = LookState(at = 10_000, live = true, loading = false)
        assertEquals("Updated 3 s ago", live.line(13_400, words))
        assertEquals("Live, the same for 40 s", live.line(50_000, words))
        assertEquals("Live, the same for 2 min", live.line(130_000, words))
        assertEquals("Updated 2 min ago", live.copy(live = false).line(130_000, words))
        assertEquals("Updated 2 min ago", live.copy(lost = true).line(130_000, words))
        assertEquals("Updated just now", live.line(10_400, words))
        assertEquals("Updated just now", live.line(9_000, words))
        assertEquals("Paused", live.copy(paused = true).line(13_000, words))
        assertEquals("Waiting for the first picture", LookState().line(0, words))
        assertEquals("No picture", LookState(refused = "No.").line(0, words))
    }

    @Test
    fun `an address is short and tells no secret`() {
        assertEquals("example.com", shortAddress("https://example.com/"))
        assertEquals("example.com/a/b", shortAddress("https://sam:secret@example.com/a/b?key=1#there"))
        assertEquals("medium.com/@sam/post", shortAddress("https://medium.com/@sam/post"))
        assertNull(shortAddress("about:blank"))
        assertNull(shortAddress(""))
    }

    @Test
    fun `the line says what came of a tap on refresh, and then how the picture is`() {
        val live = LookState(at = 10_000, live = true, loading = false)
        assertEquals("Checking…", live.copy(check = Check.Asking).line(60_000, words))
        assertEquals("Updated just now", live.copy(check = Check.Changed(60_000)).line(61_000, words))
        val same = live.copy(check = Check.Same(60_000))
        assertEquals("Checked just now · no change", same.line(69_000, words))
        assertEquals("Live, the same for 1 min", same.line(71_000, words))
        assertEquals("Checked 2 min ago · no change", same.copy(live = false).line(180_000, words))
        assertEquals("No new picture", live.copy(check = Check.Failed(60_000, null)).line(61_000, words))
        assertEquals("Live, the same for 1 min", live.copy(check = Check.Failed(60_000, null)).line(75_000, words))
    }

    @Test
    fun `the newest note is first, and one that comes again is there once`() {
        val notes = listOf(2L, 5L, 3L, 5L).fold(emptyList<PhoneNote>()) { all, id -> all.with(PhoneNote(id, "note $id")) }
        assertEquals(listOf(5L, 3L, 2L), notes.map { it.id })
        val many = (1L..30L).fold(emptyList<PhoneNote>()) { all, id -> all.with(PhoneNote(id, "note")) }
        assertEquals(20, many.size)
        assertEquals(30L, many.first().id)
    }

    @Test
    fun `a file gets a name that every app takes`() {
        val at = Instant.parse("2027-01-15T14:32:05Z")
        assertEquals("Shop cart 2027-01-15 14.32.05.jpg", fileName("Shop: cart/", "image/jpeg", at, ZoneOffset.UTC))
        assertEquals("NyX 2027-01-15 14.32.05.png", fileName("://", "image/png", at, ZoneOffset.UTC))
    }
}
