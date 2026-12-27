package dev.nyx.android.voice

/** What a recogniser tells while it listens, on the main thread. */
interface Hearing {
    fun ready()

    /** From 0 to 1. */
    fun louder(level: Float)

    /** What it understood so far of what is being said. It may still change. */
    fun partial(text: String)

    /** A piece is final, and it goes on listening by itself. */
    fun piece(text: String)

    /** It stopped listening, as it does after each pause. [text] is null when it has nothing to add. */
    fun ended(text: String?)

    fun failed(fault: Fault)
}

enum class Fault {
    /** It heard nothing, or nothing it understood. */
    Silence,

    /** It does not know the language, or not without a download. */
    Language,
    Network,
    Busy,
    NotAllowed,
    Broken,
}

/** One recogniser of the phone. It stops by itself after a pause, and may be started again. */
interface Recogniser {
    /** With [again] it goes on with what was going on before, and should make no sound about it. */
    fun start(language: String, again: Boolean, hearing: Hearing)

    /** Has it say what it still has. */
    fun finish()

    fun close()
}

/** The recognisers of the phone. */
interface Recognisers {
    enum class Place {
        /** Works on the phone itself. */
        Phone,

        /** May know more languages, and may need the network for them. */
        Network,
    }

    /** The best first. Empty when the phone has none. */
    fun all(): List<Place>

    /** Null when Android does not give it. */
    fun open(place: Place): Recogniser?
}
