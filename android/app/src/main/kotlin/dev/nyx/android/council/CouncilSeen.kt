package dev.nyx.android.council

import android.content.Context
import androidx.core.content.edit
import dev.nyx.android.link.CouncilView
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** How a Council was when it was looked at last on this phone. It stays here: the Mac does not know it. */
class CouncilSeen(context: Context) {
    private val preferences = context.getSharedPreferences("council_seen", Context.MODE_PRIVATE)

    /** [points] has how each stood, by its id. */
    @Serializable
    data class Look(val seq: Long, val points: Map<String, String> = emptyMap(), val at: Long = 0)

    fun last(council: String, branch: String?): Look? = preferences.getString(key(council, branch), null)?.let {
        try {
            Json.decodeFromString<Look>(it)
        } catch (e: IllegalArgumentException) {
            null
        }
    }

    fun looked(view: CouncilView, now: Long) = preferences.edit {
        val key = key(view.id, view.inBranch)
        putString(key, Json.encodeToString(Look(view.seq, view.points(), now)))
        // Those that were looked at longest ago go first.
        val others = preferences.all.keys - key
        if (others.size >= MOST) others.sortedBy { stored -> last(stored)?.at ?: 0 }.take(others.size - MOST + 1).forEach { remove(it) }
    }

    private fun last(key: String): Look? = key.split(' ', limit = 2).let { last(it[0], it.getOrNull(1)) }

    private fun key(council: String, branch: String?) = if (branch == null) council else "$council $branch"

    private companion object {
        const val MOST = 60
    }
}

private fun CouncilView.points(): Map<String, String> = rows.associate { it.id to "${it.revision} ${it.word}" }

/** The points that are new or stand another way than at the last [look]. Without one nothing is news. */
internal fun CouncilView.newsSince(look: CouncilSeen.Look?): List<String> =
    if (look == null || look.seq >= seq) emptyList() else points().filter { look.points[it.key] != it.value }.keys.toList()
