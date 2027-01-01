package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import dev.nyx.android.words.plainSymbols
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.modules.SerializersModule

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
    data class Working(val activity: ShownText? = null) : AgentStatus

    @Serializable
    @SerialName("waiting")
    data object Waiting : AgentStatus

    @Serializable
    @SerialName("finished")
    data object Finished : AgentStatus

    /** Its process ended. [reason] is one or two whole sentences. */
    @Serializable
    @SerialName("stopped")
    data class Stopped(val reason: ShownText? = null) : AgentStatus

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

    /** What the person asked for. */
    @Serializable
    @SerialName("prompt")
    data class Prompt(
        override val id: String,
        /** Empty when it is only pictures or files. */
        val text: String,
        val pictures: List<PictureRef> = emptyList(),
        /** Other files that went with it. */
        val files: List<SentFile> = emptyList(),
        /** The agent works, and has not read it yet. Only a newer Mac says so. */
        val queued: Boolean = false,
    ) : AgentItem

    /** What the agent says. */
    @Serializable
    @SerialName("message")
    data class Message(override val id: String, val markdown: String) : AgentItem

    /** Something the agent did. */
    @Serializable
    @SerialName("step")
    data class Step(
        override val id: String,
        val kind: Kind,
        /** For example "Read 3 files". */
        val title: ShownText,
        /** For example the folder of the files. */
        val note: ShownText? = null,
        val added: Int? = null,
        val removed: Int? = null,
        /** How a command ended, in a word or two: "1 failed". */
        val result: ShownText? = null,
        val failed: Boolean = false,
        /** It runs, or waits for the person. A Mac that does not say so tells it by the title alone. */
        val pending: Boolean = false,
        /** The few lines of output that matter, shown without being asked for. May carry colour codes. */
        val excerpt: ShownText? = null,
        /** Null until [AgentSession.detail] has asked for it. */
        val detail: StepDetail? = null,
        /** What it saw: a file it read, a screenshot it took. */
        val pictures: List<PictureRef> = emptyList(),
        /** The step started this one. */
        val agent: SubAgent? = null,
    ) : AgentItem {
        @Serializable
        enum class Kind { Read, Edit, Run, Search, Other }
    }

    /** That the agent thought. Mostly neither how long nor what is known. */
    @Serializable
    @SerialName("thought")
    data class Thought(override val id: String, val text: String? = null, val seconds: Int? = null) : AgentItem

    /** What the terminal of the agent says beside the conversation. */
    @Serializable
    @SerialName("notice")
    data class Notice(
        override val id: String,
        val kind: NoticeKind = NoticeKind.Info,
        /** One line, for example "Worked for 51s". */
        val title: ShownText? = null,
        /** The rest of it, in Markdown. */
        val text: String? = null,
    ) : AgentItem

    /** Something a newer Mac sends. It is never shown, and keeps its place for what is asked by the id of an item. */
    @Serializable
    @SerialName("unknown")
    data class Unknown(override val id: String = "") : AgentItem
}

/** A file that went with a prompt. It is on the Mac, and only its [name] and [size] in bytes come from there. */
@Serializable
data class SentFile(val name: ShownText, val size: Long? = null)

@Serializable
sealed interface StepDetail {
    @Serializable
    @SerialName("diff")
    data class Diff(val lines: List<EditLine>) : StepDetail

    /** What a command printed. May carry the colour codes of a terminal. */
    @Serializable
    @SerialName("output")
    data class Output(val text: ShownText) : StepDetail

    /** It could not be read, and [why] as a sentence for the user. Whoever opens it again asks again. */
    @Serializable
    @SerialName("unread")
    data class Unread(val why: String) : StepDetail
}

/** One line of an edit. [number] is its line in the new file, or in the old one when it was removed. */
@Serializable
data class EditLine(val kind: Kind, val text: ShownText, val number: Int? = null) {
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

    /** Who asks, when that is a subagent. It is answered like any other. */
    val agent: AskedBy?

    @Serializable
    @SerialName("permission")
    data class Permission(
        override val id: String,
        override val question: ShownText,
        /** The tool it wants to use, by the name the agent gives it: "Bash". */
        val tool: String,
        val command: ShownText? = null,
        val folder: String? = null,
        val branch: String? = null,
        /** What it does can't be undone. */
        val risky: Boolean = false,
        override val since: Long? = null,
        override val agent: AskedBy? = null,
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
        override val question: ShownText,
        val options: List<Option>,
        override val since: Long? = null,
        override val agent: AskedBy? = null,
    ) : AgentAsk

    @Serializable
    data class Option(
        /** As the agent wrote it, as it may be sent back in so many words. */
        val label: String,
        val note: ShownText? = null,
    ) {
        /** The [label] to be read here. */
        val shown: String get() = plainSymbols(label)
    }
}

/** One item of a kind that this app does not know must not cost the whole conversation. */
internal val NewerItems = SerializersModule {
    polymorphicDefaultDeserializer(AgentItem::class) { AgentItem.Unknown.serializer() }
}

/** Reads and writes the parts of a conversation. A newer Mac may send fields this app does not know yet. */
val AgentJson = Json {
    ignoreUnknownKeys = true
    serializersModule = NewerItems
    classDiscriminator = "type"
}

/** The Mac cuts at 32 KiB, and a character has 3 bytes at most here. */
private const val CUT_FROM = 10_000
