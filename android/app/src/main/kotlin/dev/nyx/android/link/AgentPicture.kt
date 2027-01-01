package dev.nyx.android.link

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/** A picture in a prompt or a step. The picture itself is read with [AgentLink.picture]. */
@Serializable
data class PictureRef(
    val id: String,
    /** Its file, when it has one. */
    val title: String? = null,
    val source: Source = Source.Tool,
    /** In pixels, when the Mac knows them. */
    val width: Int? = null,
    val height: Int? = null,
) {
    @Serializable(with = SourceNames::class)
    enum class Source {
        /** The person put it there. */
        Prompt,

        /** The agent read a file. */
        Read,

        /** A tool gave it back. */
        Tool,

        /** The same, and it is of a screen or a page. */
        Screenshot,
    }
}

/** An encoded picture, in one of the formats Android reads by itself. */
class PictureData(val bytes: ByteArray, val mime: String)

/** Takes the names however they are capitalised. One that is new is a picture of a tool. */
internal object SourceNames : KSerializer<PictureRef.Source> {
    override val descriptor = PrimitiveSerialDescriptor("PictureSource", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: PictureRef.Source) = encoder.encodeString(value.name)

    override fun deserialize(decoder: Decoder): PictureRef.Source {
        val name = decoder.decodeString()
        return PictureRef.Source.entries.find { it.name.equals(name, ignoreCase = true) } ?: PictureRef.Source.Tool
    }
}

/** The pictures an item carries. */
val AgentItem.pictures: List<PictureRef>
    get() = when (this) {
        is AgentItem.Prompt -> pictures
        is AgentItem.Step -> pictures
        is AgentItem.Message, is AgentItem.Thought, is AgentItem.Notice, is AgentItem.Unknown -> emptyList()
    }
