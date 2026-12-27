package dev.nyx.android.voice

import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Locale

class SpokenToTypedTest {
    private fun check(vararg pairs: Pair<String, String>) =
        pairs.forEach { (spoken, typed) -> assertEquals(spoken, typed, spokenToTyped(spoken)) }

    @Test
    fun `the command of the design`() = check(
        "git commit dash m “refresh the token before it expires”" to
            "git commit -m \"refresh the token before it expires\"",
    )

    @Test
    fun `dashes begin options`() = check(
        "ls dash la" to "ls -la",
        "git diff dash dash stat" to "git diff --stat",
        "git switch log hyphen in" to "git switch log-in",
    )

    @Test
    fun `dots and slashes join words, but not to the command`() = check(
        "cat src slash auth slash timeout dot ts" to "cat src/auth/timeout.ts",
        "cd slash tmp" to "cd /tmp",
        "cat dot env" to "cat .env",
        "cd dot dot" to "cd ..",
        "cd dot dot slash web" to "cd ../web",
        "dot slash run dot sh" to "./run.sh",
        "git add dot" to "git add .",
        "cd tilde slash code" to "cd ~/code",
    )

    @Test
    fun `a pipe stands alone and begins a new command`() = check(
        "ls pipe grep foo" to "ls | grep foo",
        "ls pipe cat slash tmp" to "ls | cat /tmp",
        "rm star dot log" to "rm *.log",
    )

    @Test
    fun `quotes keep what is said between them`() = check(
        "echo quote a dash and a dot quote" to "echo \"a dash and a dot\"",
        "echo open quote hi close quote now" to "echo \"hi\" now",
        "echo single quote hi single quote" to "echo 'hi'",
        "echo \"hi there\"" to "echo \"hi there\"",
        "echo quote never closed" to "echo \"never closed\"",
    )

    @Test
    fun `other joining words`() = check(
        "export NODE underscore ENV equals test" to "export NODE_ENV=test",
        "echo dollar HOME" to "echo \$HOME",
        "ssh localhost colon 22" to "ssh localhost:22",
    )

    @Test
    fun `the capital and the full stop of a sentence go`() = check(
        "Git status." to "git status",
        "README" to "README",
        "" to "",
        "   " to "",
    )

    @Test
    fun `it never presses Return`() = check(
        "ls new line" to "ls new line",
        "ls\nrm" to "ls rm",
    )

    @Test
    fun `the language has a short name`() {
        assertEquals("English (US)", languageName(Locale.US))
        assertEquals("Vietnamese", languageName(Locale.forLanguageTag("vi")))
    }

    @Test
    fun `the picture of the voice keeps the last moments`() {
        val state = (1..40).fold(SpeechState()) { state, moment -> state.louder(moment / 40f) }
        assertEquals(SpeechState.BARS, state.levels.size)
        assertEquals(1f, state.levels.last())
        assertEquals(1f, state.louder(7f).levels.last())
    }
}
