package dev.nyx.android.agent

import androidx.compose.runtime.Composable
import dev.nyx.android.R
import dev.nyx.android.agent.steps.QuietLine
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Glyphs
import dev.nyx.android.link.AgentItem.Notice
import dev.nyx.android.link.NoticeKind
import dev.nyx.android.words.Words
import dev.nyx.android.words.rememberWords

/** What the terminal of the agent said here. Only one that has more to read leads somewhere. */
@Composable
internal fun NoticeLine(notice: Notice, onOpen: () -> Unit) = QuietLine(
    notice.kind.glyph(),
    noticeInWords(notice, rememberWords()).orEmpty(),
    onOpen.takeIf { !notice.text.isNullOrBlank() },
    bad = notice.kind == NoticeKind.Error,
)

/** Its title, or what stands for one. Null when it says nothing at all. */
internal fun noticeInWords(notice: Notice, words: Words): String? {
    val title = notice.title?.takeIf { it.isNotBlank() }
    if (title != null) return if (notice.kind == NoticeKind.Agent) words.text(R.string.agent_notice_from, title) else title
    val name = when (notice.kind) {
        NoticeKind.Summary -> R.string.agent_notice_summary
        NoticeKind.Recap -> R.string.agent_notice_recap
        NoticeKind.Compacted -> R.string.agent_notice_compacted
        NoticeKind.Interrupted -> R.string.agent_notice_interrupted
        NoticeKind.Worked -> R.string.agent_notice_worked
        NoticeKind.Error -> R.string.agent_notice_error
        NoticeKind.Info, NoticeKind.Task, NoticeKind.Agent, NoticeKind.Scheduled ->
            if (notice.text.isNullOrBlank()) return null else R.string.agent_notice_note
    }
    return words.text(name)
}

private fun NoticeKind.glyph(): Glyph = when (this) {
    NoticeKind.Worked -> Glyphs.Clock
    NoticeKind.Interrupted -> Glyphs.Stop
    NoticeKind.Compacted -> Glyphs.Archive
    NoticeKind.Summary, NoticeKind.Recap -> Glyphs.TextFile
    NoticeKind.Info -> Glyphs.Info
    NoticeKind.Task -> Glyphs.Bell
    NoticeKind.Agent -> Glyphs.Chat
    NoticeKind.Scheduled -> Glyphs.Calendar
    NoticeKind.Error -> Glyphs.Risk
}
