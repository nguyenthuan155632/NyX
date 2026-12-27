package dev.nyx.android.link

import kotlinx.serialization.Serializable

/** The most the Mac takes of one upload, in bytes. A Mac that says nothing takes pictures only. */
@Serializable
data class Limits(
    val picture: Int = MOST_UPLOADED,
    /** Null when it takes no files but pictures. */
    val file: Int? = null,
)
