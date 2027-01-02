package dev.nyx.android.link

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Something that is read from the Mac. */
@Serializable
sealed interface Loaded<out T> {
    @Serializable
    @SerialName("loading")
    data object Loading : Loaded<Nothing>

    /**
     * What was read last. [stale] means the Mac could not be asked again since, and [readAt] is when it was read,
     * in Unix seconds.
     */
    @Serializable
    @SerialName("ready")
    data class Ready<T>(val value: T, val stale: Boolean = false, val readAt: Long? = null) : Loaded<T>

    /**
     * Nothing could be read. [message] says why, in words for the person. When it is [gone], the Mac does not have it
     * any more, and to ask again is of no use.
     */
    @Serializable
    @SerialName("failed")
    data class Failed(val message: String, val gone: Boolean = false) : Loaded<Nothing>
}

/** The value, or null while there is none. */
fun <T> Loaded<T>.valueOrNull(): T? = (this as? Loaded.Ready)?.value

/** Reads and writes what [GitLink] and [FindingsLink] carry. A newer Mac may send fields this app does not know. */
val LinkJson = Json {
    ignoreUnknownKeys = true
    classDiscriminator = "type"
}
