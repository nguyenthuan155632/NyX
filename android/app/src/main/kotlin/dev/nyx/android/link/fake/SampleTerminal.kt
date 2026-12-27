package dev.nyx.android.link.fake

import dev.nyx.android.link.TermColor
import dev.nyx.android.link.TermCursor
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermRun
import dev.nyx.android.link.TermScreen

/** The content of the terminal designs. */
object SampleTerminal {
    private const val PLACE = "{b:~/code/api-server} on {m:fix/login-timeout}"
    const val PROMPT = "{g:❯ }"

    private val tests = listOf(
        PLACE,
        "${PROMPT}pnpm test auth",
        "{g: ✓ }session.test.ts {k:(12)}{k:          240ms}",
        "{g: ✓ }token.test.ts {k:(8)}{k:             118ms}",
        "{r: ✗ }timeout.test.ts {k:(5)}{y:           402ms}",
        "{r:   × refreshes before expiry}",
        "     expected {g:200}, got {r:401}",
        "{k:     at timeout.test.ts:48:22}",
        "",
        " Tests  {r:1 failed}, {g:24 passed}{k: (25)}",
        " Time   1.8s",
        "${PROMPT}git status -s",
        "{r: M }src/auth/session.ts",
    )

    private val search = listOf(
        "{r: M }src/auth/timeout.ts",
        "{r:?? }src/auth/clock.ts",
        "${PROMPT}rg \"setTimeout\" src/auth",
        "{m:src/auth/timeout.ts}{g::31:} {r:setTimeout}(refresh, ttl)",
        "{m:src/auth/session.ts}{g::77:} {r:setTimeout}(expire, left)",
    )

    private val listing = listOf(
        "",
        "${PROMPT}git diff --stat",
        " src/auth/session.ts | {g:++++}{r:--}",
        " src/auth/timeout.ts | {g:++++++++}{r:---}",
        " 2 files changed, 16 insertions, 7 deletions",
        "",
        "${PROMPT}ls",
        "{b:docs}   package.json  {b:src}   tsconfig.json",
        "{b:infra}  README.md     {b:test}  {g:run.sh}",
    )

    private val server = listOf(
        PLACE,
        "${PROMPT}pnpm dev",
        "{c:ready}  listening on {B:http://localhost:4000}",
        "{k:14:31:02 }{g:200} GET  /health          3ms",
        "{k:14:31:09 }{g:200} POST /auth/refresh   41ms",
        "{k:14:31:22 }{y:401} GET  /me              6ms",
        "{k:14:31:22 }{g:200} POST /auth/refresh   38ms",
        "{k:14:31:23 }{g:200} GET  /me              9ms",
    ) + (0..5).map { serverLine("14:31:4$it", it) }

    private val agent = listOf(
        "{y:●} Reading {b:src/auth/timeout.ts}",
        "  The refresh starts at the moment of expiry, so a slow",
        "  request always finds the old token.",
        "",
        "{g:●} Edited {b:src/auth/timeout.ts} {g:+8} {r:-3}",
        "{g:●} Ran {b:pnpm test auth}",
        "  {g:25 passed}",
        "",
        "╭──────────────────────────────────────────╮",
        "│ {k:Tell the agent what to do next}           │",
        "╰──────────────────────────────────────────╯",
    )

    val shell: List<TermLine> = (tests + search).map(::term)
    val shellLong: List<TermLine> = (tests + search + listing).map(::term)
    val shellShort: List<TermLine> = tests.map(::term)
    val devServer: List<TermLine> = server.map(::term)
    val agentPane: List<TermLine> = agent.map(::term)
    val failed: List<TermLine> = listOf(
        "{k:Last output}",
        "{r:zsh: /opt/homebrew/bin/zsh: not found}",
        "",
        "{y:The shell stopped with code 127.}",
    ).map(::term)

    /** Everything a cell can look like. Not in the designs. */
    val styles: List<TermLine> = listOf(
        TermLine(
            listOf(
                TermRun("bold ", bold = true),
                TermRun("italic ", italic = true),
                TermRun("underline", underline = true),
                TermRun(" "),
                TermRun("dim ", dim = true),
                TermRun("inverse", inverse = true),
                TermRun(" "),
                TermRun("strike", strike = true),
            ),
        ),
        TermLine(
            listOf(TermRun("日本語", wide = true), TermRun(" and "), TermRun("🚀", wide = true), TermRun(" and Việt")),
        ),
        TermLine((0..15).map { TermRun("  ", bg = TermColor.Ansi(it)) }),
        TermLine(listOf(TermRun("true colour", fg = TermColor.Rgb(0xE07A5F), bg = TermColor.Rgb(0x203040)))),
    )

    /** The end of an agent's screen on a wide pane of the Mac, with signs that few fonts have. */
    fun wide(cols: Int = 180): TermScreen {
        val rule = "─".repeat(cols)
        val lines = listOf(
            "{g:⏺} I moved the token check in front of the retry, so a request that comes back with 401 is sent once more with a fresh token and never with the one that has just expired.",
            "",
            "{g:⏺} Bash(pnpm vitest run src/auth --reporter=verbose --coverage --coverage.reporter=text-summary)",
            "  {k:⎿}  {g:✓} src/auth/token.test.ts {k:(12 tests)}   {g:✓} src/auth/session.test.ts {k:(8 tests)}   {g:✓} src/auth/timeout.test.ts {k:(5 tests)}   {k:Duration  2.31s}",
            "",
            "{y:✻} Worked for 1m 12s",
            "",
            "{k:$rule}",
        ).map(::term)
        val foot = listOf("{k:$rule}", "  {m:⏵⏵ bypass permissions on} {k:(shift+tab to cycle)}".padEnd(cols - 14) + "{k:Context left until auto-compact: 34%}").map(::term)
        val prompt = "❯ now do the same for the refresh that runs in the background, and add a test for the case where both of them expire within the same second"
        return TermScreen(cols, lines.size + 1 + foot.size, lines + term(prompt) + foot, TermCursor(row = lines.size, col = prompt.length))
    }

    fun serverLine(time: String, count: Int): String =
        "{k:$time }{g:200} GET  /items/${210 + count}         ${4 + count % 6}ms"

    /** A screen that holds [lines] and, unless [prompt] is null, an input line with the cursor after it. */
    fun screen(lines: List<TermLine>, prompt: String? = PROMPT, cols: Int = 51, rows: Int = 40): TermScreen {
        val last = prompt?.let(::term)
        return TermScreen(
            cols = cols,
            rows = rows,
            lines = lines + listOfNotNull(last),
            cursor = TermCursor(
                row = lines.size,
                col = last?.runs.orEmpty().sumOf { it.text.length },
                blinking = false,
                visible = last != null,
            ),
        )
    }
}
