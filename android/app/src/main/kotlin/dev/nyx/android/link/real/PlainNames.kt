package dev.nyx.android.link.real

import dev.nyx.android.link.Pane
import dev.nyx.android.link.PilotPrompt
import dev.nyx.android.link.Workspace

/**
 * The names without the mark that a program turns in front of them while it works, as in "◑ Claude Code". The app has
 * signs of its own for that, and a mark that turns would draw every page anew with each step.
 */
internal fun Workspace.withPlainNames() = Workspace(
    windows.map { window ->
        window.copy(
            tabs = window.tabs.map { tab ->
                tab.copy(title = tab.title.plainName(), panes = tab.panes.map { it.plain() })
            },
        )
    },
)

/** A prompt that came through Pilot is known by the words of the person. */
private fun Pane.plain() =
    copy(name = name.plainName(), detail = detail?.let(PilotPrompt::preview), question = question?.let(PilotPrompt::preview))

internal fun String.plainName(): String = Mark.replaceFirst(this, "").ifBlank { this }

/** Dots of a Braille cell, quarters of a circle and the stars of Claude Code, also when they are asked to be drawn as text. */
private val Mark = Regex("^\\s*[\\u2800-\\u28FF\\u25D0-\\u25D3\\u2722\\u2733\\u2736\\u273B\\u273D\\u00B7]\\uFE0E?\\uFE0F?\\s+")
