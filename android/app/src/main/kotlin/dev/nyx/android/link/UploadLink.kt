package dev.nyx.android.link

import java.io.File

/**
 * The way for a picture or another file of the phone to the Mac, beside [NyxLink]. It is sent first, which gives a word for it, and then
 * goes to an agent or to a terminal by that word. Whatever does not work is a [NotTaken].
 */
interface UploadLink {
    /**
     * Sends [what] and gives its word, good for as long as the Mac keeps it. [onSent] hears how many bytes
     * the Mac has. An upload that is cancelled is given up.
     */
    suspend fun upload(what: Upload, onSent: (Int) -> Unit = {}): Result<String>

    /** Gives the agent in [pane] the files and [text], which may be empty, with Return. */
    suspend fun reply(pane: Long, text: String, files: List<String>): Result<Unit>

    /** Pastes the path of the file into the terminal of [pane], without Return. */
    suspend fun paste(pane: Long, file: String): Result<Unit>
}

/**
 * What is sent: a [file] in the cache of this app, which is read only while it is on its way. The Mac knows the few
 * [mime]s of a picture; that of another file only says what the phone takes it for. [name] is shown there.
 */
class Upload(val file: File, val mime: String, val name: String, val kind: Kind = Kind.Picture) {
    /** [id] is what the Mac calls it. */
    enum class Kind(val id: String) {
        Picture("image"),

        /** Anything, as it is. */
        Document("file"),
    }

    val size: Int get() = file.length().toInt()
}

/** The Mac did not take it. The message is a sentence for the user. */
class NotTaken(val why: Why, message: String) : Exception(message) {
    enum class Why {
        /** Pictures and files from phones are switched off on the Mac. */
        Off,

        /** The person keeps the pane on the Mac. */
        Kept,

        /** The agent asks something, and an answer has no room for a file. */
        Asks,

        /** The Mac does not have the file any more. It has to be sent once more. */
        Gone,

        /** The connection was lost, and nothing was done. */
        Lost,

        /** It may have got as far as the prompt, or all the way: only a look at the terminal tells. */
        MayBeThere,

        Other,
    }
}

/** The most a Mac takes of a picture when it says nothing else, in bytes. */
const val MOST_UPLOADED = 12 * 1024 * 1024

/** With one text, together with other files. */
const val MOST_PICTURES = 4
