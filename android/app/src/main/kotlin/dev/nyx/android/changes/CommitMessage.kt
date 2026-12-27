package dev.nyx.android.changes

/** Git and most tools show so much of the first line. */
const val SUMMARY_LENGTH = 72

/** A message as it is sent, and what could be better about it. Null while there is nothing to send. */
data class CommitMessage(val text: String, val hint: String?)

/**
 * The first line is the summary. The body stands apart from it by an empty line, as git expects, so one is put in
 * when the person did not.
 */
fun commitMessage(typed: String): CommitMessage? {
    val lines = typed.lines().map { it.trimEnd() }.dropWhile { it.isEmpty() }.dropLastWhile { it.isEmpty() }
    val summary = lines.firstOrNull()?.trimStart() ?: return null
    val body = lines.drop(1).dropWhile { it.isEmpty() }
    val length = summary.codePointCount(0, summary.length)
    return CommitMessage(
        text = if (body.isEmpty()) summary else (listOf(summary, "") + body).joinToString("\n"),
        hint = if (length > SUMMARY_LENGTH) "The first line has $length letters. Git shows $SUMMARY_LENGTH." else null,
    )
}
