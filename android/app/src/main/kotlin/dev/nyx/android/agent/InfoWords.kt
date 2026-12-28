package dev.nyx.android.agent

import dev.nyx.android.R
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.words.Words

// What an agent runs with, in words. Pure functions.

/** "Opus 5.6 · high · 14 % · $0.32", with what is known. Null when nothing of it is. */
fun AgentInfo.line(words: Words): String? = joined(listOf(model, effort, context(words), cost), words)

/** The same in short, for a row on the home page: "Opus 5.6 · 14 %". */
fun AgentInfo.shortLine(words: Words): String? = joined(listOf(model, context(words)), words)

/** What it may do unasked, when that is not as usual. */
val AgentInfo.unusualMode: String? get() = mode?.takeIf { it.isNotBlank() && it != "default" }

fun AgentInfo.context(words: Words): String? = contextPct?.let { words.text(R.string.agent_info_percent, it.coerceIn(0, 100)) }

/** What a new session has of this one: "Opus 5.6 · high effort · bypass permissions · in nyx". [folder] is that of the tab. */
fun sessionLike(info: AgentInfo?, folder: String?, words: Words): String {
    val mode = info?.unusualMode?.let { if (it == "plan" || it == "auto") words.text(R.string.new_session_mode, it) else it }
    val place = (info?.cwd?.takeIf { it.isNotBlank() } ?: folder)?.trim()?.let { path -> path.trimEnd('/').substringAfterLast('/').ifEmpty { path } }
    val parts = listOf(
        info?.model,
        info?.effort?.takeIf { it.isNotBlank() }?.let { words.text(R.string.new_session_effort, it) },
        mode,
        place?.takeIf { it.isNotEmpty() }?.let { words.text(R.string.new_session_in, it) },
    )
    // It may take two lines, and none of them begins with a dot.
    val line = joined(parts, words)?.replace(" ·", "\u00A0·") ?: return words.text(R.string.new_session_like)
    // The name of a model is left as it is.
    return if (info?.model.isNullOrBlank()) line.replaceFirstChar { it.uppercase() } else line
}

internal fun joined(parts: List<String?>, words: Words): String? =
    parts.filterNot { it.isNullOrBlank() }.filterNotNull().reduceOrNull { line, part -> words.text(R.string.agent_info_and, line, part) }
