package dev.nyx.android.link

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow

/** What the app knows about its connection to the Mac. */
sealed interface LinkState {
    /** No pairing is stored: the app asks for the code. */
    data object Unpaired : LinkState

    /** Looking for the Mac, or pairing with it. */
    data object Searching : LinkState

    /** The Mac was found and looks at the code. */
    data object Checking : LinkState

    /** Shown once, until [NyxLink.acknowledgePaired]. */
    data class JustPaired(val macName: String) : LinkState

    /** [triesLeft] is how many more codes the Mac takes after a wrong one, when it says so. */
    data class Unreachable(val reason: Reason, val triesLeft: Int? = null) : LinkState

    data class Connected(val macName: String) : LinkState

    /** Paired, but NyX on the Mac is too old for this app: [macVersion] where [neededVersion] is the least. */
    data class VersionMismatch(val macName: String, val macVersion: String, val neededVersion: String) : LinkState

    /** Was connected, the link dropped, trying again. [lastSeen] is when it dropped, in Unix seconds. */
    data class Reconnecting(val macName: String, val lastSeen: Long? = null) : LinkState

    enum class Reason {
        NotAnswering,
        WrongCode,
        CodeExpired,

        /** The phone itself has no network. */
        NoNetwork,
    }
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

    /** From [LinkState.Unreachable], [LinkState.VersionMismatch] or [LinkState.Reconnecting]. */
    fun retry()

    /** From [LinkState.JustPaired] to [LinkState.Connected]. */
    fun acknowledgePaired()

    fun unpair()

    /** In [NEW_WINDOW] when no window is open. */
    fun newTab(window: Long)

    /** Sends a line of text to a waiting agent. */
    fun answer(pane: Long, text: String)

    /** What did not work, each a sentence to show the user once. */
    val problems: Flow<String> get() = emptyFlow()

    companion object {
        /** No window has this id: the Mac opens one. */
        const val NEW_WINDOW = 0L
    }
}
