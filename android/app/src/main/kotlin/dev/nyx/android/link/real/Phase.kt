package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason

/** Where the link stands. It knows a little more than the screens are [shown]. */
internal sealed interface Phase {
    val shown: LinkState

    data object Unpaired : Phase {
        override val shown = LinkState.Unpaired
    }

    /** The user wants to pair once more. The pairing with [mac] is kept until that worked. */
    data class Again(val mac: String) : Phase {
        override val shown = LinkState.PairAgain(mac)
    }

    data class Searching(val address: String) : Phase {
        override val shown = LinkState.Searching(address)
    }

    data class Failed(val reason: Reason) : Phase {
        override val shown = LinkState.Unreachable(reason)
    }

    /** A pairing is stored. [seen] is false until the user has gone on from the screen that says so. */
    data class Paired(val mac: String, val seen: Boolean, val way: Way = Way.Down()) : Phase {
        override val shown = when {
            !seen -> LinkState.JustPaired(mac)
            else -> when (way) {
                Way.Up -> LinkState.Connected(mac)
                Way.Silent -> LinkState.Connected(mac, answering = false)
                Way.OtherVersion -> LinkState.VersionMismatch(mac)
                Way.Unknown -> LinkState.NotKnown(mac)
                is Way.Down -> LinkState.Reconnecting(mac, way.lastSeen, way.tailscaleOff, way.tried)
            }
        }
    }
}

/** How it is with the Mac this phone is paired with. */
internal sealed interface Way {
    data object Up : Way

    /** The session is open, and the Mac did not answer the last question on it. */
    data object Silent : Way

    /** Not [tried] before the first try has ended. */
    data class Down(val lastSeen: Long? = null, val tailscaleOff: Boolean = false, val tried: Boolean = false) : Way

    data object OtherVersion : Way

    /** It says that it does not know this phone. Anybody at its address could say so, so nothing is given up for it. */
    data object Unknown : Way
}

/** What moves the link from one [Phase] to the next. */
internal sealed interface Move {
    data class Search(val address: String) : Move

    /** [kept] is the Mac of the pairing that is still stored, if there is one. */
    data class Cancel(val kept: String? = null) : Move

    data class Fail(val reason: Reason) : Move

    data class Pair(val mac: String) : Move

    data object Acknowledge : Move

    /** Goes on with the pairing that is stored. */
    data class Resume(val mac: String) : Move

    data class Again(val mac: String) : Move

    /** A session is open. [mac] is what the Mac calls itself now. */
    data class Up(val mac: String) : Move

    data class Down(val lastSeen: Long? = null, val tailscaleOff: Boolean = false) : Move

    /** Nothing comes from the Mac, or it does again. */
    data object Silent : Move

    data object Answers : Move

    data object OtherVersion : Move

    data object Unknown : Move

    data object Forget : Move
}

/** The phase after [move]. One that does not fit the phase changes nothing. */
internal fun Phase.after(move: Move): Phase = when (move) {
    is Move.Search -> Phase.Searching(move.address)
    // A pairing that is stored is only ever given up by Forget.
    is Move.Cancel -> if (this is Phase.Paired) this else move.kept?.let(Phase::Again) ?: Phase.Unpaired
    is Move.Fail -> if (this is Phase.Searching) Phase.Failed(move.reason) else this
    is Move.Pair -> Phase.Paired(move.mac, seen = false)
    Move.Acknowledge -> if (this is Phase.Paired) copy(seen = true) else this
    is Move.Resume -> Phase.Paired(move.mac, seen = true)
    is Move.Again -> Phase.Again(move.mac)
    is Move.Up -> if (this is Phase.Paired) copy(mac = move.mac, way = Way.Up) else this
    is Move.Down -> when {
        this !is Phase.Paired -> this
        // What the Mac said last says more than that it is quiet now.
        way == Way.OtherVersion || way == Way.Unknown -> this
        else -> copy(way = Way.Down(move.lastSeen, move.tailscaleOff, tried = true))
    }
    Move.Silent -> if (this is Phase.Paired && way == Way.Up) copy(way = Way.Silent) else this
    Move.Answers -> if (this is Phase.Paired && way == Way.Silent) copy(way = Way.Up) else this
    Move.OtherVersion -> if (this is Phase.Paired) copy(way = Way.OtherVersion) else this
    Move.Unknown -> if (this is Phase.Paired) copy(way = Way.Unknown) else this
    Move.Forget -> Phase.Unpaired
}
