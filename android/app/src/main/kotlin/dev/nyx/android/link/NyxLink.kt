package dev.nyx.android.link

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow

/** What the app knows about its connection to the Mac. */
sealed interface LinkState {
    /** No pairing is stored: the app asks for the code. */
    data object Unpaired : LinkState

    /** The user wants to pair once more. The pairing with [macName] stays until that worked, or [NyxLink.cancel]. */
    data class PairAgain(val macName: String) : LinkState

    /** Connecting to the Mac at [address], or pairing with it. */
    data class Searching(val address: String? = null) : LinkState

    /** The Mac was found and looks at the code. */
    data object Checking : LinkState

    /** Shown once, until [NyxLink.acknowledgePaired]. */
    data class JustPaired(val macName: String) : LinkState

    /** [triesLeft] is how many more codes the Mac takes after a wrong one, when it says so. */
    data class Unreachable(val reason: Reason, val triesLeft: Int? = null) : LinkState

    /** While it is not [answering] nothing is given up yet: it may only be slow. */
    data class Connected(val macName: String, val answering: Boolean = true) : LinkState

    /**
     * Paired, but NyX on the Mac and this app do not fit together. When the Mac says so, it has [macVersion] where
     * [neededVersion] is the least.
     */
    data class VersionMismatch(
        val macName: String,
        val macVersion: String? = null,
        val neededVersion: String? = null,
    ) : LinkState

    /** The Mac says that it does not know this phone. The pairing is kept, see [NyxLink.pairAgain]. */
    data class NotKnown(val macName: String) : LinkState

    /**
     * Was connected, the link dropped, trying again. [lastSeen] is when it dropped, in Unix seconds. With
     * [tailscaleOff] it cannot come back before the user turns Tailscale on. While the app has only just started and
     * the first try is still under way it is not [tried]: nobody knows yet whether the Mac is there.
     */
    data class Reconnecting(
        val macName: String,
        val lastSeen: Long? = null,
        val tailscaleOff: Boolean = false,
        val tried: Boolean = true,
    ) : LinkState

    enum class Reason {
        NotAnswering,
        WrongCode,
        CodeExpired,

        /** The phone itself has no network. */
        NoNetwork,

        /** The phone is not in a tailnet, so nothing there can answer. */
        TailscaleOff,

        /** Too many wrong codes were tried: the Mac takes none for some minutes. */
        TooManyTries,

        /** NyX on the Mac and this app do not fit together. */
        OtherVersion,
    }
}

/** What a pairing link says, before anything is done with it. */
sealed interface LinkReading {
    /** The Mac calls itself [macName] and should be at [address]. Whoever made the link chose both. */
    data class Offer(val macName: String, val address: String) : LinkReading

    data object NoLink : LinkReading

    /** It leads to a Mac outside of Tailscale. */
    data object NotTailscale : LinkReading
}

/** What not every NyX on a Mac sends to a phone. [id] is how the Mac says that it does. */
enum class Feature(val id: String) {
    Terminals("term"),
    TerminalPictures("term_pictures"),
    Agents("agent"),
    Git("git"),
    Findings("findings"),
    Look("look"),
    Uploads("upload"),
    UploadFiles("upload_files"),
    Discard("git_discard"),

    /** Another agent like one that is there, in a tab of its own. */
    NewSessions("agent_like"),

    /** A tab with a program of choice in a folder that the Mac offers. */
    NewTabs("new_session"),

    /** Folders whose projects are offered there without being open. */
    Workspaces("workspaces"),

    /** The name of a tab, and its end. */
    TabMenu("tab_menu"),

    /** How much of their limits the agents have used. */
    Usage("usage"),

    /** Two agents that work out a plan together, and what of it waits for the person. */
    Council("council"),
}

/** The app's only way to the NyX on the Mac. Every call returns at once; the flows tell what came of it. */
interface NyxLink {
    val state: StateFlow<LinkState>

    /** Null until the first snapshot arrives. */
    val workspace: StateFlow<Workspace?>

    /** The paired Mac in detail, or null while there is none. */
    val mac: StateFlow<MacInfo?>

    /** What else the Mac has for this app. Null until it was asked the first time. */
    val features: StateFlow<Set<Feature>?>

    /** How much the Mac takes from the phone. */
    val limits: StateFlow<Limits> get() = OldLimits

    /** Tells whether the panes still have the numbers they had. */
    val run: StateFlow<Run> get() = OnlyRun

    /** Where a Mac was paired last, as the user would type it. */
    val lastAddress: String? get() = null

    /** Six characters the user typed, for the Mac at [lastAddress]. */
    fun pair(code: String)

    /** Only reads a pairing link. The user is asked before [pairScanned] follows it. */
    suspend fun readLink(payload: String): LinkReading

    /** Pairs as a link says that was scanned, pasted, shared or opened. */
    fun pairScanned(payload: String)

    /** The user typed the Mac's address by hand. False when it is no address to try, which is told. */
    fun pairAt(address: String, code: String): Boolean

    /** From [LinkState.NotKnown] to [LinkState.PairAgain]. */
    fun pairAgain()

    /** Stops pairing: back to typing the code, and from there to the pairing that is still stored, if there is one. */
    fun cancel()

    /** From any state in which the Mac is not reached. */
    fun retry()

    /** From [LinkState.JustPaired] to [LinkState.Connected]. */
    fun acknowledgePaired()

    fun unpair()

    /** In [NEW_WINDOW] when no window is open. */
    fun newTab(window: Long)

    /** Sends a line of text to a waiting agent. A failure has the reason of the Mac, as a sentence for the user. */
    suspend fun answer(pane: Long, text: String): Result<Unit>

    /** What did not work, each a sentence to show the user once. */
    val problems: Flow<String> get() = emptyFlow()

    companion object {
        /** No window has this id: the Mac opens one. */
        const val NEW_WINDOW = 0L
    }
}

private val OldLimits: StateFlow<Limits> = MutableStateFlow(Limits())
