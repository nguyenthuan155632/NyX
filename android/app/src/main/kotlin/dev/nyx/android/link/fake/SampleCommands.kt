package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentCommand

/** What can be typed after a "/" to the agents of the sample. */
object SampleCommands {
    val all = listOf(
        AgentCommand("/changelog", about = "Write the entry for what is staged", args = "[version]", source = "project"),
        AgentCommand("/db:migrate", about = "Make a migration and try it on a copy", args = "<name>", source = "project"),
        AgentCommand("/standup", about = "Sum up what was done since yesterday", source = "user"),
        AgentCommand("/release-check", source = "skill"),
        AgentCommand("/tests:flaky", about = "Run a test until it fails", args = "<test> [times]", source = "plugin"),
        AgentCommand("/clear", listOf("/reset", "/new"), "Start a new session with empty context", "[name]", "builtin"),
        AgentCommand("/compact", about = "Free up context by summarizing the conversation so far", args = "[instructions]", source = "builtin"),
        AgentCommand("/context", about = "Show what fills the context", args = "[all]", source = "builtin"),
        AgentCommand("/model", about = "Switch the model", args = "[model]", source = "builtin", opens = "menu"),
        AgentCommand("/usage", listOf("/cost", "/stats"), "Show cost, plan limits and activity", source = "builtin", opens = "menu"),
    )

    /** Those of Codex, which has its skills after a "$". */
    val codex = listOf(
        AgentCommand("\$release-notes", about = "Write down what is new for who uses it", source = "skill"),
        AgentCommand("\$tidy-up", about = "Put the files of a folder in order", source = "skill"),
        AgentCommand("/compact", about = "Free up context by summarizing the conversation so far", source = "builtin"),
        AgentCommand("/model", about = "Choose the model", source = "builtin", opens = "menu"),
        AgentCommand("/skills", about = "Use skills", source = "builtin", opens = "menu"),
    )
}
