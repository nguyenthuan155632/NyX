package dev.nyx.android.main

import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Glyphs
import kotlinx.serialization.Serializable

@Serializable
data object WorkspaceRoute

@Serializable
data object ChangesRoute

@Serializable
data object FindingsRoute

@Serializable
data object SettingsRoute

/** One pane of one tab. The ids are those of the workspace snapshot. */
@Serializable
data class TerminalRoute(val window: Long, val tab: Long, val pane: Long)

enum class Destination(val label: String, val glyph: Glyph, val route: Any) {
    Workspace("Workspace", Glyphs.Workspace, WorkspaceRoute),
    Changes("Changes", Glyphs.Changes, ChangesRoute),
    Findings("Findings", Glyphs.Findings, FindingsRoute),
    Settings("Settings", Glyphs.Settings, SettingsRoute),
}

/** The conversation of the agent in one pane, with the same ids. */
@Serializable
data class AgentRoute(val window: Long, val tab: Long, val pane: Long)
