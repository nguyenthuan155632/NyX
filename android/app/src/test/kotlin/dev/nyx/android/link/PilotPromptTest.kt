package dev.nyx.android.link

import dev.nyx.android.link.PilotPrompt.Kind
import dev.nyx.android.link.PilotPrompt.Target
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The texts are those of the tests in src/pilot and src/app/pilot, which make them. */
class PilotPromptTest {
    private fun point(letter: Char, ref: String = "p_4k9v0c2m7x1qhd3t") =
        "To highlight $letter while explaining, run nyx pilot point $ref \"short label\""

    @Test
    fun `of a terminal`() {
        val text = "hello\n\nTarget A · terminal · ⏺ Hello! How can I help?\n> ⏺ Hello! How can I help?\n>\n>   more\n${point('A')}"
        val pilot = PilotPrompt.of(text)!!
        assertEquals("hello", pilot.words)
        assertEquals(listOf(Target('A', Kind.Terminal, "Hello! How can I help?", "Hello! How can I help?\n\n  more")), pilot.targets)
        assertEquals("Hello! How can I help?", pilot.targets.single().line)
    }

    @Test
    fun `of a file and of a diff, with words of several paragraphs`() {
        val text = "Why?\n\nAnd how?\n\nTarget A · editor · src/login.rs:4 · unsaved\n>     let user = ask();\n${point('A')}\n\n" +
            "Target B · git diff · src/login.rs:41-42 · staged\n> -old\n> +new\n[cut here: 20 more characters are not shared]\n${point('B')}"
        val pilot = PilotPrompt.of(text)!!
        assertEquals("Why?\n\nAnd how?", pilot.words)
        assertEquals(
            listOf(
                Target('A', Kind.Editor, "src/login.rs:4 · unsaved", "    let user = ask();"),
                Target('B', Kind.Diff, "src/login.rs:41-42 · staged", "-old\n+new", "cut here: 20 more characters are not shared"),
            ),
            pilot.targets,
        )
    }

    @Test
    fun `of pages, one of them private, without words`() {
        val text = "Target A · web · part of a private page\n[not shared: a private page]\n\n" +
            "Target B · web · button “Publish” · https://app.example\n> Publish\nComputed styles:\n> size: 180px × 44px\n> border: none\n${point('B')}"
        val pilot = PilotPrompt.of(text)!!
        assertEquals("", pilot.words)
        assertEquals("not shared: a private page", pilot.targets[0].line)
        assertEquals(listOf("size: 180px × 44px", "border: none"), pilot.targets[1].styles)
        assertEquals("not shared: a private page", PilotPrompt.preview(text))
    }

    @Test
    fun `anything else stays as it is`() {
        val good = "hello\n\nTarget A · terminal · x\n> x\n${point('A')}"
        val others = listOf(
            "hello",
            "Target practice",
            "hello\nTarget A · terminal · x\n> x",
            "$good\nand more",
            "$good\n\nand more",
            good.replace("terminal", "window"),
            good.replace("highlight A", "highlight B"),
            "$good\n\n${good.removePrefix("hello\n\n")}",
        )
        for (text in others) {
            assertNull(text, PilotPrompt.of(text))
            assertEquals(text, PilotPrompt.preview(text))
        }
        assertEquals("hello", PilotPrompt.preview("$good\n"))
    }
}
