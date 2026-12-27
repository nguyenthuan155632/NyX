package dev.nyx.android.link

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** What the agent is doing. */
@Serializable
sealed interface AgentStatus {
    /** The conversation is being read. */
    @Serializable
    @SerialName("loading")
    data object Loading : AgentStatus

    /** It runs, and nothing was asked of it yet. */
    @Serializable
    @SerialName("ready")
    data object Ready : AgentStatus

    /** [activity] is what it does at this moment, such as "Editing timeout.test.ts". */
    @Serializable
    @SerialName("working")
    data class Working(val activity: String? = null) : AgentStatus

    @Serializable
    @SerialName("waiting")
    data object Waiting : AgentStatus

    @Serializable
    @SerialName("finished")
    data object Finished : AgentStatus

    /** Its process ended. [reason] is one or two whole sentences. */
    @Serializable
    @SerialName("stopped")
    data class Stopped(val reason: String? = null) : AgentStatus

    /** The link is down. [last] is what the agent was doing when it dropped. */
    @Serializable
    @SerialName("read-only")
    data class ReadOnly(val last: AgentStatus? = null) : AgentStatus

    /** No conversation can be read for this pane. Its terminal still shows everything. */
    @Serializable
    @SerialName("unavailable")
    data object Unavailable : AgentStatus
}

@Serializable
sealed interface AgentItem {
    val id: String

    /** Unix seconds when it was said or done, when the Mac tells. */
    val at: Long?

    /** What the person asked for. */
    @Serializable
    @SerialName("prompt")
    data class Prompt(
        override val id: String,
        /** Empty when it is only a picture. */
        val text: String,
        val pictures: List<PictureRef> = emptyList(),
        override val at: Long? = null,
    ) : AgentItem

    /** What the agent says. */
    @Serializable
    @SerialName("message")
    data class Message(override val id: String, val markdown: String, override val at: Long? = null) : AgentItem

    /** Something the agent did. */
    @Serializable
    @SerialName("step")
    data class Step(
        override val id: String,
        val kind: Kind,
        /** For example "Read 3 files". */
        val title: String,
        /** For example the folder of the files. */
        val note: String? = null,
        val added: Int? = null,
        val removed: Int? = null,
        /** How a command ended, in a word or two: "1 failed". */
        val result: String? = null,
        val failed: Boolean = false,
        /** The few lines of output that matter, shown without being asked for. May carry colour codes. */
        val excerpt: String? = null,
        /** Null until [AgentSession.detail] has asked for it. */
        val detail: StepDetail? = null,
        /** What it saw: a file it read, a screenshot it took. */
        val pictures: List<PictureRef> = emptyList(),
        override val at: Long? = null,
    ) : AgentItem {
        @Serializable
        enum class Kind { Read, Edit, Run, Search, Other }
    }
}

@Serializable
sealed interface StepDetail {
    @Serializable
    @SerialName("diff")
    data class Diff(val lines: List<EditLine>) : StepDetail

    /** What a command printed. May carry the colour codes of a terminal. */
    @Serializable
    @SerialName("output")
    data class Output(val text: String) : StepDetail
}

/** One line of an edit. [number] is its line in the new file, or in the old one when it was removed. */
@Serializable
data class EditLine(val kind: Kind, val text: String, val number: Int? = null) {
    @Serializable
    enum class Kind { Same, Added, Removed, Gap }
}

/** Something only the person can answer. */
@Serializable
sealed interface AgentAsk {
    /** Names this ask, so that an answer never reaches the next one. */
    val id: String
    val question: String

    /** Unix seconds when it began to wait. */
    val since: Long?

    @Serializable
    @SerialName("permission")
    data class Permission(
        override val id: String,
        override val question: String,
        /** The tool it wants to use, by the name the agent gives it: "Bash". */
        val tool: String,
        val command: String? = null,
        val folder: String? = null,
        val branch: String? = null,
        /** What it does can't be undone. */
        val risky: Boolean = false,
        override val since: Long? = null,
    ) : AgentAsk {
        /** The Mac sent only the beginning of the [command], as it is very long. */
        val isCut: Boolean get() = command != null && command.length > CUT_FROM && command.endsWith("…")

        /** Not to be approved with one tap. */
        val isGrave: Boolean get() = risky || isCut
    }

    @Serializable
    @SerialName("choice")
    data class Choice(
        override val id: String,
        override val question: String,
        val options: List<Option>,
        override val since: Long? = null,
    ) : AgentAsk

    @Serializable
    data class Option(val label: String, val note: String? = null)
}

/** Reads and writes the parts of a conversation. A newer Mac may send fields this app does not know yet. */
val AgentJson = Json {
    ignoreUnknownKeys = true
    classDiscriminator = "type"
}

/** The Mac cuts at 32 KiB, and a character has 3 bytes at most here. */
private const val CUT_FROM = 10_000
