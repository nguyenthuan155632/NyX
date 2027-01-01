package dev.nyx.android.link

import dev.nyx.android.words.ShownText
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** The folders that have a folder for every project, "workspaces" for the person. */
@Serializable
data class Projects(@SerialName("parents") val folders: List<ProjectFolder> = emptyList())

/** One of them. The [id] is no path, and [label] is only to be shown. */
@Serializable
data class ProjectFolder(
    val id: String,
    val label: ShownText,
    /** Who named it. */
    val from: String = "",
    /** How many folders of it are offered. Null when it could not be looked at. */
    @SerialName("folders") val count: Int? = null,
    /** Why none of them is offered, or not all, as a sentence for the person. */
    val error: ShownText? = null,
) {
    /** What is in the config file of NyX is taken out there. */
    val canRemove: Boolean get() = from == PHONE

    val isOnMac: Boolean get() = from == CONFIG

    companion object {
        const val PHONE = "phone"
        const val CONFIG = "config"
    }
}
