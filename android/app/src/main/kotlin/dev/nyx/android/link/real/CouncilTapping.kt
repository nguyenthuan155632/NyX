package dev.nyx.android.link.real

import android.content.Context
import androidx.core.content.edit
import dev.nyx.android.link.CouncilTap
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonClassDiscriminator
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/**
 * Something that happened to what was done to a Council here. The library has the rules for it, as they are those of the
 * protocol; the app only keeps what it gives back. Times are in milliseconds since 1970.
 */
@OptIn(ExperimentalSerializationApi::class)
@Serializable
@JsonClassDiscriminator("t")
internal sealed interface CouncilStep {
    /** The app was started. */
    @Serializable
    @SerialName("reopened")
    data object Reopened : CouncilStep

    @Serializable
    @SerialName("tap")
    data class Tap(val council: String, val branch: String? = null, @SerialName("do") val what: JsonElement, val now: Long) : CouncilStep

    @Serializable
    @SerialName("answered")
    data class Answered(val op: String, val answer: JsonElement) : CouncilStep

    @Serializable
    @SerialName("lost")
    data class Lost(val op: String) : CouncilStep

    @Serializable
    @SerialName("forget")
    data class Forget(val op: String) : CouncilStep

    /** The Council as it is now. */
    @Serializable
    @SerialName("seen")
    data class Seen(val council: String, val branch: String? = null, val view: JsonElement, val now: Long) : CouncilStep

    @Serializable
    @SerialName("again")
    data class Again(val op: String, val now: Long) : CouncilStep
}

/** What came of it: what is to be kept, and then sent, or why [not]. */
@Serializable
internal data class CouncilStepped(val taps: JsonObject, val send: Request.CouncilAct? = null, val not: CouncilTap.State? = null)

/** All of them, as they stand in [CouncilStepped.taps]. */
@Serializable
internal data class KeptTaps(val taps: List<CouncilTap> = emptyList())

/** Keeps them over a restart. What is written is there when [write] is back. */
internal interface TapStore {
    fun read(): String
    fun write(taps: String)
}

internal class StoredTaps(context: Context) : TapStore {
    private val preferences = context.getSharedPreferences("council_taps", Context.MODE_PRIVATE)

    override fun read(): String = preferences.getString(TAPS, null).orEmpty()

    override fun write(taps: String) = preferences.edit(commit = true) { putString(TAPS, taps) }

    private companion object {
        const val TAPS = "taps"
    }
}
