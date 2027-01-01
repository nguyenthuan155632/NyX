package dev.nyx.android.home.tabs

import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.Tab
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.WorkspaceJson
import dev.nyx.android.settings.SessionChoice
import dev.nyx.android.settings.SessionPicks
import dev.nyx.android.words.phoneWords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SessionFormTest {
    private val options = SessionOptions(
        listOf(SessionFolder("a", "~/a"), SessionFolder("b", "~/b")),
        listOf(SessionProgram("shell"), SessionProgram("claude", listOf(SessionModel("m", "Opus")), listOf("low"), listOf("plan")), SessionProgram("codex", efforts = listOf("low"))),
    )

    private fun form(last: SessionChoice = SessionChoice(), folder: String? = null, at: String? = null) = formOf(options, last, folder, at, onlyOpen = false)

    @Test
    fun `it begins with an agent, in the folder of the tab, and the one that was tapped goes before`() {
        assertEquals("claude", form().program?.program)
        assertEquals(listOf("a", "b", "a"), listOf(form(), form(at = "~/b"), form(folder = "a", at = "~/b")).map { it.folder?.id })
    }

    @Test
    fun `where folders are offered that are not open, only an open one is chosen without the person`() {
        fun of(folders: List<SessionFolder>, folder: String? = null) = formOf(options.copy(folders = folders), SessionChoice(), folder, null, onlyOpen = true)
        val closed = of(options.folders)
        assertNull(closed.folder)
        assertNull(closed.order(1, "Go"))
        assertEquals("b", of(options.folders, "b").folder?.id)
        assertEquals("o", of(options.folders + SessionFolder("o", "~/o", open = true)).folder?.id)
    }

    /** The label of a folder is changed for the letters of a phone as it is read, and so is that of a tab. */
    @Test
    fun `a folder with a symbol in its name is found again`() {
        val tab = WorkspaceJson.decodeFromString<Tab>("""{"id":1,"title":"a","folder":"~/☀ sun","branch":null,"layout":{"type":"pane","pane":2},"panes":[]}""")
        val read = WorkspaceJson.decodeFromString<SessionOptions>("""{"folders":[{"id":"a","label":"~/a"},{"id":"s","label":"~/☀ sun"}],"programs":[{"program":"claude"}]}""")
        assertEquals("s", formOf(read, SessionChoice(), null, tab.folder, onlyOpen = true).folder?.id)
    }

    @Test
    fun `what was chosen last is there again, without what is not offered any more`() {
        val last = SessionChoice("claude", mapOf("claude" to SessionPicks("gone", "low", "plan"), "codex" to SessionPicks(effort = "low")))
        assertEquals(TabOrder(1, "a", "claude", null, "low", "plan", "Go"), form(last).order(1, " Go "))
        assertEquals("low", form(last.copy(program = "codex")).picks.effort)
        assertEquals("claude", form(last.copy(program = "gone")).program?.program)
    }

    @Test
    fun `only what the Mac offers is asked for, and a shell gets neither options nor a prompt`() {
        assertEquals(Pick.entries.toList(), form().asks)
        assertEquals(listOf(Pick.Folder, Pick.Effort), form(SessionChoice("codex")).asks)
        val shell = form(SessionChoice("shell"))
        assertEquals(listOf(Pick.Folder), shell.asks)
        assertEquals(TabOrder(1, "a", "shell"), shell.order(1, "rm -rf build"))
        assertNull(formOf(SessionOptions(), SessionChoice(), null, null, onlyOpen = false).order(1, ""))
    }

    @Test
    fun `a choice is kept for its program`() {
        val one = SessionChoice().with(form(), Pick.Effort, "low")
        assertEquals("claude" to SessionPicks(effort = "low"), one.program to one.options["claude"])
        val two = one.with(form(one.copy(program = "codex")), Pick.Effort, "low")
        assertEquals(setOf("claude", "codex"), two.options.keys)
        assertEquals(two, two.with(form(two), Pick.Folder, "b"))
    }

    @Test
    fun `what runs in a tab is told in lines, and the rest is counted`() {
        val words = phoneWords()
        fun lines(commands: List<String>, others: Int) = runningLines(TabClosing.Running(commands, others), words)
        assertEquals(listOf("pnpm dev"), lines(listOf("pnpm dev"), 0))
        assertEquals(listOf("pnpm dev", "and 2 more"), lines(listOf("pnpm dev"), 2))
        assertEquals(listOf("1 program"), lines(emptyList(), 1))
        assertEquals("and 3 more", lines(List(8) { "c$it" }, 1).last())
    }

    @Test
    fun `a folder that was chosen and is gone leaves none, and nothing can be started`() {
        for (gone in listOf(form(at = "~/gone"), form(folder = "gone"), form(folder = "gone", at = "~/b"))) {
            assertNull(gone.folder)
            assertNull(gone.order(1, "Go"))
            assertEquals("Choose a folder", gone.shown(Pick.Folder, phoneWords()))
        }
    }
}
