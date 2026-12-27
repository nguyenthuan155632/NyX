package dev.nyx.android.link

import kotlinx.coroutines.flow.StateFlow

/** What the app knows about its connection to the Mac. */
sealed interface LinkState {
    /** No pairing is stored: the app asks for the code. */
    data object Unpaired : LinkState

    /** Looking for the Mac, or pairing with it. */
    data object Searching : LinkState

    /** Shown once, until [NyxLink.acknowledgePaired]. */
    data class JustPaired(val macName: String) : LinkState

    data class Unreachable(val reason: Reason) : LinkState

    data class Connected(val macName: String) : LinkState

    /** Was connected, the link dropped, trying again. */
    data class Reconnecting(val macName: String) : LinkState

    enum class Reason { NotAnswering, WrongCode, CodeExpired }
}

/** The app's only way to the NyX on the Mac. Every call returns at once; the flows tell what came of it. */
interface NyxLink {
    val state: StateFlow<LinkState>

    /** Null until the first snapshot arrives. */
    val workspace: StateFlow<Workspace?>

    /** Six characters the user typed; the Mac is found on the network. */
    fun pair(code: String)

    /** The text of the scanned QR code. */
    fun pairScanned(payload: String)

    /** The user typed the Mac's address by hand. */
    fun pairAt(address: String, code: String)

    /** Stops searching and goes back to [LinkState.Unpaired]. */
    fun cancel()

    /** From [LinkState.Unreachable] or [LinkState.Reconnecting]. */
    fun retry()

    /** From [LinkState.JustPaired] to [LinkState.Connected]. */
    fun acknowledgePaired()

    fun unpair()

    fun newTab(window: Long)

    /** Sends a line of text to a waiting agent. */
    fun answer(pane: Long, text: String)
}
