package dev.nyx.android.words

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/**
 * [text] with its symbols as letters instead of coloured pictures: programs mean "⏺" as a bullet. Emoji that are
 * always pictures stay, and so do those that ask for it, as a keyboard writes them. Only for showing: what is copied
 * keeps what it was made of.
 */
fun plainSymbols(text: String): String {
    val first = text.indexOfFirst { it in Twins || it in Letters }
    if (first < 0) return text
    return buildString(text.length + 8) {
        append(text, 0, first)
        for (at in first until text.length) {
            val char = text[at]
            val next = text.getOrNull(at + 1)
            val twin = Twins[char]
            when {
                next == AS_PICTURE || next == JOINER || text.getOrNull(at - 1) == JOINER || text.hasSkinAt(at + 1) -> append(char)
                twin != null -> append(twin)
                char in Letters && next != AS_LETTER -> append(char).append(AS_LETTER)
                else -> append(char)
            }
        }
    }
}

private const val AS_LETTER = '\uFE0E'
private const val AS_PICTURE = '\uFE0F'
private const val JOINER = '\u200D'

private fun String.hasSkinAt(at: Int): Boolean =
    getOrNull(at) == '\uD83C' && getOrNull(at + 1) in '\uDFFB'..'\uDFFF'

/** Of the keys of a player phones have only pictures, or nothing at all. A terminal shows the same instead. */
private val Twins: Map<Char, String> = mapOf(
    '⏴' to "◀$AS_LETTER", '⏵' to "▶$AS_LETTER", '⏶' to "▲", '⏷' to "▼", '⏸' to "‖", '⏹' to "■", '⏺' to "●",
)

/** What Android has a letter for besides the picture, and Unicode wants as a letter unless told otherwise. */
private val Letters: Set<Char> = (
    "‼⁉ℹ↔↕↖↗↘↙↩↪⌨⏏⏭⏮⏯⏱⏲Ⓜ▪▫▶◀◻◼☀☁☂☃☄☎☑☘☝☠☢☣☦☪☮☯☸☹☺♀♂♟♠♣♥♦♨♻♾⚒⚔⚕⚖⚗⚙⚛⚜⚠⚧⚰⚱⛈⛏⛑⛓⛩⛰⛱⛴⛷⛸⛹" +
        "✂✈✉✌✍✏✒✔✖✝✡✳✴❄❇❣❤➡⤴⤵⬅⬆⬇〰〽㊗㊙"
    ).toSet()

/** A text of the Mac that is only read here. */
typealias ShownText = @Serializable(with = ShownTextSerializer::class) String

internal object ShownTextSerializer : KSerializer<String> {
    override val descriptor = PrimitiveSerialDescriptor("ShownText", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: String) = encoder.encodeString(value)

    override fun deserialize(decoder: Decoder): String = plainSymbols(decoder.decodeString())
}
