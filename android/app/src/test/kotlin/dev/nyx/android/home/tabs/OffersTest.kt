package dev.nyx.android.home.tabs

import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.text.Normalizer

class OffersTest {
    private fun folder(label: String, open: Boolean = false, used: Long? = null) = SessionFolder(label, label, open, used)

    @Test
    fun `open folders come first, then those used lately, then the others as the Mac has them`() {
        val all = listOf(
            folder("~/z", open = true), folder("~/a", open = true, used = 9), folder("~/w/b"), folder("~/w/c", used = 5), folder("~/w/a"), folder("~/w/d", used = 7),
        )
        assertEquals(listOf("~/z", "~/a", "~/w/d", "~/w/c", "~/w/b", "~/w/a"), foldersInOrder(all).map { it.label })
    }

    @Test
    fun `a folder goes by its last part, and its parent is beside it`() {
        fun parts(label: String) = folder(label).offer().let { it.name to it.note }
        assertEquals("blog" to "~/workspaces", parts("~/workspaces/blog"))
        assertEquals("code" to "~", parts("~/code"))
        assertEquals("tmp" to "/", parts("/tmp"))
        assertEquals("~" to null, parts("~"))
        assertEquals("/" to null, parts("/"))
        assertEquals("a" to "~/a", parts("~/a/a"))
    }

    @Test
    fun `any part of the path finds it, in large or small letters and without marks`() {
        val blog = folder("~/Workspaces/My-Blog").offer()
        for (part in listOf("blog", "WORK", "spaces/my", " my-b ", "~/w")) assertTrue(part, blog.has(part))
        assertFalse(blog.has("shop"))
        val project = folder(Normalizer.normalize("~/Dự án/Đơn hàng", Normalizer.Form.NFD)).offer()
        for (part in listOf("du an", "Dự án", "don", "đơn")) assertTrue(part, project.has(part))
    }

    @Test
    fun `a model has its id beside its name when that is another, and both find it`() {
        val opus = SessionModel("claude-opus-5-6[1m]", "Opus 5.6 (1M context)").offer()
        assertEquals("claude-opus-5-6[1m]", opus.note)
        assertTrue(opus.has("1M c") && opus.has("claude-opus") && opus.has("[1m]"))
        assertEquals(null, SessionModel("gpt-6", "gpt-6").offer().note)
    }
}
