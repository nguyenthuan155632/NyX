package dev.nyx.android.link

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/** What an [AgentItem.Notice] is about. */
@Serializable(with = NoticeKindNames::class)
enum class NoticeKind {
    /** The turn is over, and how long it took. */
    Worked,

    /** The person stopped the agent. */
    Interrupted,
    Compacted,

    /** What the agent goes on from after that. */
    Summary,

    /** What was done, for a person who was away. */
    Recap,
    Info,

    /** What came of something in the background. */
    Task,

    /** Another agent speaks to this one. */
    Agent,

    /** A prompt that was planned for now. */
    Scheduled,

    /** The agent could not go on. */
    Error,
}

/** A kind that is new is shown as [NoticeKind.Info]. */
internal object NoticeKindNames : KSerializer<NoticeKind> {
    override val descriptor = PrimitiveSerialDescriptor("NoticeKind", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: NoticeKind) = encoder.encodeString(value.name.lowercase())

    override fun deserialize(decoder: Decoder): NoticeKind {
        val name = decoder.decodeString()
        return NoticeKind.entries.find { it.name.equals(name, ignoreCase = true) } ?: NoticeKind.Info
    }
}
