package dev.nyx.android.link

import dev.nyx.android.link.Pane.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class EditorsTest {
    private fun pane(id: Long, kind: Kind = Kind.Shell) = Pane(id, "$id", kind, Pane.State.Idle)
    private fun leaf(id: Long) = Layout.Leaf(id)
    private fun tab(id: Long, layout: Layout, vararg panes: Pane) = Tab(id, "$id", null, null, layout, panes.toList())
    private fun of(vararg tabs: Tab) = Workspace(listOf(Window(1, 1, tabs.toList())))

    @Test
    fun `its neighbour takes the room of an editor`() {
        val inner = Layout.Split(false, 0.3f, leaf(2), leaf(3))
        val shown = of(tab(9, Layout.Split(true, 0.5f, leaf(1), inner), pane(1), pane(2, Kind.Editor), pane(3, Kind.Web))).withoutEditors()
        assertEquals(listOf(tab(9, Layout.Split(true, 0.5f, leaf(1), leaf(3)), pane(1), pane(3, Kind.Web))), shown.windows.single().tabs)
        assertEquals(setOf(2L), shown.editors)
    }

    @Test
    fun `a tab with nothing else is not there`() {
        val editors = tab(9, Layout.Split(true, 0.5f, leaf(1), leaf(2)), pane(1, Kind.Editor), pane(2, Kind.Editor))
        val shown = of(editors, tab(8, leaf(3), pane(3))).withoutEditors()
        assertEquals(listOf(8L), shown.windows.single().tabs.map { it.id })
    }

    @Test
    fun `without an editor everything stays as it is`() {
        val all = of(tab(8, leaf(3), pane(3, Kind.Agent)))
        assertSame(all, all.withoutEditors())
    }
}
