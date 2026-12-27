package dev.nyx.android.terminal

import org.junit.Assert.assertEquals
import org.junit.Test

class ComposerTest {
    /** The text in the pane after everything a keyboard did. */
    private class Pane {
        val composer = Composer()
        var text = ""

        fun apply(edit: TypedEdit) {
            text = text.dropLast(edit.erase) + edit.text
        }

        fun compose(vararg versions: String) = versions.forEach { apply(composer.compose(it)) }
        fun commit(word: String) = apply(composer.commit(word))
    }

    @Test
    fun `a Vietnamese word is typed while it is built, and once`() {
        val pane = Pane()
        pane.compose("t", "ti", "tie", "tiê", "tiên", "tiêng", "tiếng")
        assertEquals("tiếng", pane.text)
        pane.commit("tiếng")
        pane.commit(" ")
        pane.compose("V", "Vi", "Vie", "Viê", "Việ", "Việt")
        pane.commit("Việt")
        assertEquals("tiếng Việt", pane.text)
    }

    @Test
    fun `the commit of a word that is there sends nothing`() {
        val composer = Composer()
        composer.compose("ls")
        assertEquals(TypedEdit(0, ""), composer.commit("ls"))
    }

    @Test
    fun `a commit without composing is typed as it is`() {
        assertEquals(TypedEdit(0, "q"), Composer().commit("q"))
    }

    @Test
    fun `only the end that differs is typed again`() {
        val composer = Composer()
        composer.compose("comit")
        assertEquals(TypedEdit(2, "mit"), composer.commit("commit"))
    }

    @Test
    fun `a word given up by the keyboard stays, and the next one is new`() {
        val pane = Pane()
        pane.compose("git")
        pane.composer.finish()
        pane.compose("s")
        assertEquals("gits", pane.text)
    }

    @Test
    fun `emptying the open word erases it`() {
        val pane = Pane()
        pane.compose("ab", "a", "")
        assertEquals("", pane.text)
    }

    @Test
    fun `deleting before the open word keeps the word`() {
        val pane = Pane()
        pane.commit("xy")
        pane.compose("ab")
        pane.apply(pane.composer.deleteBefore(1))
        assertEquals("xab", pane.text)
    }

    @Test
    fun `a character outside the basic plane is erased once`() {
        val composer = Composer()
        composer.compose("🚀")
        assertEquals(TypedEdit(1, "x"), composer.compose("x"))
    }
}
