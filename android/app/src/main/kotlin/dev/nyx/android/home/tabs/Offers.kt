package dev.nyx.android.home.tabs

import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionModel
import java.text.Normalizer

// What a list to choose from has, in which order, and what of it a search finds. Pure functions.

/** One of a list: [id] is what is sent, [name] what tells it from the others, and [note] the rest, which is quiet. */
data class Offer(val id: String, val name: String, val note: String? = null, val isOpen: Boolean = false, private val whole: String = name) {
    /** Any part of it will do, in large or small letters, with or without their marks. */
    fun has(search: String): Boolean {
        val part = plain(search.trim())
        return listOfNotNull(whole, note).any { plain(it).contains(part, ignoreCase = true) }
    }
}

/** From so many on they are searched and not only looked through. */
const val MANY_OFFERS = 8

/** Those that are open on the Mac, then those in which a phone began something, the last one first, then the others as the Mac has them. */
fun foldersInOrder(folders: List<SessionFolder>): List<SessionFolder> {
    val (open, closed) = folders.partition { it.open }
    val (used, others) = closed.partition { it.used != null }
    return open + used.sortedByDescending { it.used } + others
}

/** Many of them are in the same folder, so each goes by its last part. */
fun SessionFolder.offer(): Offer {
    val name = label.trimEnd('/').substringAfterLast('/')
    // The home folder and the disk itself are in nothing.
    if (name.isEmpty() || name == label) return Offer(id, label, isOpen = open)
    return Offer(id, name, label.trimEnd('/').removeSuffix(name).let { if (it.length > 1) it.dropLast(1) else it }, open, label)
}

fun SessionModel.offer() = Offer(id, name, id.takeIf { it != name })

/** Letters without their marks: "du an" finds "Dự án". A Mac may also write a letter and its mark as two signs. */
private fun plain(text: String): String = Normalizer.normalize(text, Normalizer.Form.NFD).replace(Marks, "").replace('đ', 'd').replace('Đ', 'D')

private val Marks = Regex("\\p{Mn}+")
