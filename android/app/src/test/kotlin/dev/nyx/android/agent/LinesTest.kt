package dev.nyx.android.agent

import dev.nyx.android.agent.markdown.Block
import dev.nyx.android.agent.markdown.Documents
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Notice
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.link.NoticeKind
import dev.nyx.android.link.fake.SampleAnswers
import dev.nyx.android.link.fake.SampleLong
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LinesTest {
    private fun lines(vararg items: AgentItem) = linesOf(entriesOf(items.toList(), StepKeys()))

    @Test
    fun `an answer has a row for each of its blocks`() {
        val lines = lines(Prompt("p", "Why?"), Message("m", "Because.\n\n- one\n- two\n\n```sh\nls\n```"))
        assertEquals(listOf("p", "m", "m block 1", "m block 2", "m block 3"), lines.map { it.key })
        assertEquals(
            listOf(Entry.Said::class, Block.Paragraph::class, Block.Item::class, Block.Item::class, Block.Code::class),
            lines.map { it.kind },
        )
    }

    @Test
    fun `the rows that were there stay as they are while an answer grows`() {
        val before = lines(Message("m", "First.\n\nSecond."))
        val after = lines(Message("m", "First.\n\nSecond.\n\nThird."))
        assertEquals(before.first(), after.first())
        assertEquals(before.map { it.key to it.content }, after.take(2).map { it.key to it.content })
        assertEquals(3, after.size)
    }

    @Test
    fun `no row that was there changes when earlier ones are read, also not by the space around it`() {
        val now = arrayOf(Prompt("p", "Why?"), Message("m", "First.\n\n# Second"), Prompt("q", "And then?"))
        for (earlier in listOf(Message("m0", "Done."), Prompt("p0", "Begin"))) {
            assertEquals(lines(*now), lines(earlier, *now).drop(1))
        }
    }

    @Test
    fun `quiet lines stand close, and what the person said has room`() {
        val worked = Notice("n", NoticeKind.Worked)
        val spaces = lines(worked, Prompt("p", "Why?"), Thought("t"), worked.copy(id = "n2"), worked.copy(id = "n3"), Message("m", "Because."), Prompt("q", "And?"))
        assertEquals(listOf(12, 12, 0, 0, 4, 20, 0), spaces.map { it.space.value.toInt() })
    }

    @Test
    fun `no two rows of a long day have the same key`() {
        val lines = lines(*SampleLong.day().toTypedArray())
        assertTrue(lines.size > 300)
        assertEquals(lines.size, lines.map { it.key }.toSet().size)
    }

    @Test
    fun `an answer is read once`() {
        val text = SampleAnswers.ALL_OF_MARKDOWN
        Documents.read(listOf(text), TerminalColors.Light)
        assertEquals(0, Documents.unread(listOf(text)))
        assertSame(Documents.of(text), Documents.of(text))
        val code = Documents.of(text).filterIsInstance<Block.Code>().first()
        assertSame(Documents.code(code.text, code.language, TerminalColors.Light), Documents.code(code.text, code.language, TerminalColors.Light))
    }
}
