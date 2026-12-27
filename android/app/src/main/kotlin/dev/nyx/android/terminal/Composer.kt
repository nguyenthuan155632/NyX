package dev.nyx.android.terminal

/** First [erase] characters go, then [text] is typed. */
data class TypedEdit(val erase: Int, val text: String)

/**
 * Turns the unfinished words of a keyboard into plain typing.
 *
 * A keyboard may hold a word open and rewrite it ("a", "â", "ân") until it commits it. A terminal has no
 * unfinished text, and waiting for the commit would hide what is typed and keep "q" from a pager. So every
 * version is typed at once, and the next one only corrects what is different. The commit of a word that is
 * already there then sends nothing.
 */
class Composer {
    var word = ""
        private set

    fun compose(text: String): TypedEdit = correct(text).also { word = text }

    fun commit(text: String): TypedEdit = correct(text).also { word = "" }

    /** The keyboard leaves the word as it is. */
    fun finish() {
        word = ""
    }

    /** Deletes around the open word, which keyboards count as not being there. */
    fun deleteBefore(count: Int): TypedEdit =
        if (word.isEmpty()) TypedEdit(count, "") else TypedEdit(count + word.characters().size, word)

    private fun correct(text: String): TypedEdit {
        val old = word.characters()
        val new = text.characters()
        val same = old.zip(new).takeWhile { (a, b) -> a == b }.size
        return TypedEdit(old.size - same, new.drop(same).joinToString(""))
    }
}
