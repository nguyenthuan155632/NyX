package dev.nyx.android.usage

import dev.nyx.android.R
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.words.Words
import dev.nyx.android.words.elapsed

// The words of the page. Times are in Unix seconds, by the clock of the Mac.

/** "5h" and "7d", and "Opus · 7d" of a limit for one model, which can have several. */
fun UsageWindow.name(words: Words): String {
    val span = span(minutes, words)
    return if (label.isNullOrBlank()) span else words.text(R.string.usage_of_model, label, span)
}

/** "Resets in 1d 11h". Null when nobody said when. */
fun UsageWindow.resets(now: Long, words: Words): String? {
    val left = (resetsAt ?: return null) - now
    return when {
        left <= 0 -> words.text(R.string.usage_over)
        left < 60 -> words.text(R.string.usage_resets_soon)
        else -> words.text(R.string.usage_resets, span((left / 60).coerceAtMost(Int.MAX_VALUE.toLong()).toInt(), words))
    }
}

/** What stands for how much is used. What is over says nothing about the window that has begun since. */
fun UsageWindow.percent(now: Long, words: Words): String =
    if (isOver(now)) words.text(R.string.usage_unknown) else words.text(R.string.usage_percent, usedPct)

/** Only for one that is older than the rest. */
fun UsageWindow.age(now: Long, words: Words): String? =
    seenAt?.takeUnless { isOver(now) }?.let { elapsed(it, now, words) }?.let { words.text(R.string.usage_as_of, it) }

/** "7 days: 41% used", as "7d" is not a word. */
fun UsageWindow.aloud(now: Long, words: Words): String {
    val span = elapsed(0, minutes * 60L, words) ?: span(minutes, words)
    val name = if (label.isNullOrBlank()) span else words.text(R.string.pane_status_with, label, span)
    return if (isOver(now)) words.text(R.string.usage_read_aloud_unknown, name) else words.text(R.string.usage_read_aloud, name, usedPct)
}

/** "Updated 3 min ago" */
fun ProgramUsage.updated(now: Long, words: Words): String? {
    val ago = elapsed(seenAt ?: return null, now, words) ?: return words.text(R.string.look_updated_now)
    return words.text(R.string.look_updated, ago)
}

/** "Max plan" */
fun ProgramUsage.planName(words: Words): String? =
    plan?.trim()?.takeIf { it.isNotEmpty() }?.let { words.text(R.string.usage_plan, it.replaceFirstChar(Char::uppercase)) }

/** The two largest parts that are not 0: "1d 11h", "2h 5m", "7d". */
private fun span(minutes: Int, words: Words): String {
    val days = minutes / DAY
    val hours = minutes % DAY / 60
    fun both(first: String, second: String?) = if (second == null) first else words.text(R.string.usage_two_parts, first, second)
    val inHours = hours.takeIf { it > 0 }?.let { words.text(R.string.usage_hours, it) }
    val inMinutes = (minutes % 60).takeIf { it > 0 }?.let { words.text(R.string.usage_minutes, it) }
    return when {
        days > 0 -> both(words.text(R.string.usage_days, days), inHours)
        inHours != null -> both(inHours, inMinutes)
        else -> words.text(R.string.usage_minutes, minutes)
    }
}

private const val DAY = 24 * 60
