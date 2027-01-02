package dev.nyx.android.link

import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.descriptors.nullable
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.longOrNull

/** A Unix time in seconds. What is none is null, and does not keep the rest from being read. */
@OptIn(ExperimentalSerializationApi::class)
internal object ClockTime : KSerializer<Long?> {
    override val descriptor = Long.serializer().descriptor.nullable

    override fun deserialize(decoder: Decoder): Long? {
        val said = (decoder as JsonDecoder).decodeJsonElement() as? JsonPrimitive ?: return null
        return (said.longOrNull ?: said.doubleOrNull?.toLong())?.takeIf { it in 1..LATEST }
    }

    override fun serialize(encoder: Encoder, value: Long?) = if (value == null) encoder.encodeNull() else encoder.encodeLong(value)

    /** Far ahead, and still less than any time of today in milliseconds. */
    private const val LATEST = 99_999_999_999L
}
