package dev.nyx.android.main

import androidx.annotation.StringRes
import dev.nyx.android.R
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

enum class Destination(@param:StringRes val label: Int, val glyph: Glyph, val route: Any) {
    Workspace(R.string.main_workspace, Glyphs.Workspace, WorkspaceRoute),
    Changes(R.string.main_changes, Glyphs.Changes, ChangesRoute),
    Findings(R.string.main_findings, Glyphs.Findings, FindingsRoute),
    Settings(R.string.main_settings, Glyphs.Settings, SettingsRoute),
}

/** The conversation of the agent in one pane, with the same ids. */
@Serializable
data class AgentRoute(val window: Long, val tab: Long, val pane: Long)

/**
 * The conversation of the subagent that the step [item] in [pane] started, and what it is called. [parent] is the step
 * of the subagent it belongs to, when the agent itself did not start it.
 */
@Serializable
data class SubAgentRoute(val pane: Long, val item: String, val name: String, val parent: String? = null)
