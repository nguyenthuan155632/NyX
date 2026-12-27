package dev.nyx.android.link

/**
 * The way for a picture of the phone to the Mac, beside [NyxLink]. It is sent first, which gives a word for it, and then
 * goes to an agent or to a terminal by that word. Whatever does not work is a [NotTaken].
 */
interface UploadLink {
    /**
     * Sends [picture] and gives its word, good for as long as the Mac keeps the picture. [onSent] hears how many bytes
     * the Mac has. An upload that is cancelled is given up.
     */
    suspend fun upload(picture: Upload, onSent: (Int) -> Unit = {}): Result<String>

    /** Gives the agent in [pane] the pictures and [text], which may be empty, with Return. */
    suspend fun reply(pane: Long, text: String, files: List<String>): Result<Unit>

    /** Pastes the path of the picture into the terminal of [pane], without Return. */
    suspend fun paste(pane: Long, file: String): Result<Unit>
}

/** A picture as it is sent. [mime] is one of those the Mac takes, and [name] is only shown there. */
class Upload(val bytes: ByteArray, val mime: String, val name: String)

/** The Mac did not take it. The message is a sentence for the user. */
class NotTaken(val why: Why, message: String) : Exception(message) {
    enum class Why {
        /** Pictures from phones are switched off on the Mac. */
        Off,

        /** The person keeps the pane on the Mac. */
        Kept,

        /** The agent asks something, and an answer has no room for a picture. */
        Asks,

        /** The Mac does not have the picture any more. It has to be sent once more. */
        Gone,

        /** The connection was lost, and nothing was done. */
        Lost,

        /** It may have got as far as the prompt, or all the way: only a look at the terminal tells. */
        MayBeThere,

        Other,
    }
}

/** The most the Mac takes, in bytes. */
const val MOST_UPLOADED = 12 * 1024 * 1024

/** With one text. */
const val MOST_PICTURES = 4
