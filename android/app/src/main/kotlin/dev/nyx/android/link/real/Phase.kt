package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason

/** Where the link stands. It knows a little more than the screens are [shown]. */
internal sealed interface Phase {
    val shown: LinkState

    data object Unpaired : Phase {
        override val shown = LinkState.Unpaired
    }

    data object Searching : Phase {
        override val shown = LinkState.Searching
    }

    data class Failed(val reason: Reason) : Phase {
        override val shown = LinkState.Unreachable(reason)
    }

    /** A pairing is stored. [seen] is false until the user has gone on from the screen that says so. */
    data class Paired(val mac: String, val seen: Boolean, val online: Boolean) : Phase {
        override val shown = when {
            !seen -> LinkState.JustPaired(mac)
            online -> LinkState.Connected(mac)
            else -> LinkState.Reconnecting(mac)
        }
    }
}

/** What moves the link from one [Phase] to the next. */
internal sealed interface Move {
    data object Search : Move

    data object Cancel : Move

    data class Fail(val reason: Reason) : Move

    data class Pair(val mac: String) : Move

    data object Acknowledge : Move

    /** A session is open. [mac] is what the Mac calls itself now. */
    data class Up(val mac: String) : Move

    data object Down : Move

    data object Forget : Move
}

/** The phase after [move]. One that does not fit the phase changes nothing. */
internal fun Phase.after(move: Move): Phase = when (move) {
    Move.Search -> if (this is Phase.Paired) this else Phase.Searching
    // A pairing that is stored is only ever given up by Forget.
    Move.Cancel -> if (this is Phase.Paired) this else Phase.Unpaired
    is Move.Fail -> if (this is Phase.Searching) Phase.Failed(move.reason) else this
    is Move.Pair -> Phase.Paired(move.mac, seen = false, online = false)
    Move.Acknowledge -> if (this is Phase.Paired) copy(seen = true) else this
    is Move.Up -> if (this is Phase.Paired) copy(mac = move.mac, online = true) else this
    Move.Down -> if (this is Phase.Paired) copy(online = false) else this
    Move.Forget -> Phase.Unpaired
}
