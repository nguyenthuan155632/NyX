package dev.nyx.android.agent

import dev.nyx.android.link.AgentItem

/** What an agent writes into its prompt where a picture was put. */
private val Marker = Regex("""\[Image #\d+]""")
private val Gaps = Regex("[ \t]{2,}")

private val Path = Regex("""@/\S.*""")

/**
 * What the person said. The pictures stand above it, so what stands for them in the text says nothing more. While it is
 * queued the Mac has only what stands for them, and the paths of files: they are shown only when there is nothing else.
 */
internal val AgentItem.Prompt.said: String
    get() = when {
        queued -> withoutMarkers(text).lines().filterNot { Path.matches(it.trim()) }.joinToString("\n").trim()
            .ifEmpty { if (pictures.isEmpty() && files.isEmpty()) text else "" }
        pictures.isEmpty() -> text
        else -> withoutMarkers(text)
    }

internal fun withoutMarkers(text: String): String {
    if (!Marker.containsMatchIn(text)) return text
    // The other lines stay as they are: code keeps its spaces.
    return text.lines().mapNotNull { line ->
        if (!Marker.containsMatchIn(line)) return@mapNotNull line
        Marker.replace(line, " ").replace(Gaps, " ").trim().ifEmpty { null }
    }.joinToString("\n").trim()
}
