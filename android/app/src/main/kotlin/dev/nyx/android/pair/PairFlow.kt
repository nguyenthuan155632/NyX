package dev.nyx.android.pair

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import dev.nyx.android.link.NyxLink
import dev.nyx.android.pair.scan.ScanRoute

/** What the user chose to look at; the rest of the flow follows from the state of the link. */
private enum class Step { NoMac, TypeCode, Scan }

private data class Shown(val state: LinkState, val step: Step) {
    /** The step only matters where the user can choose one. */
    val screen: Any get() = if (state.asksForCode || state is LinkState.Unreachable) this else state
}

/**
 * Everything before the workspace. [state] is any state but connected. After a Mac was unpaired the flow starts
 * with saying so ([unpaired]) instead of with the welcome. A link that was scanned or pasted goes to [onLink],
 * which asks before anything is done with it.
 */
@Composable
fun PairFlow(link: NyxLink, state: LinkState, unpaired: Boolean = false, onLink: (String) -> Unit = {}) {
    var step by rememberSaveable { mutableStateOf(if (unpaired && state !is LinkState.PairAgain) Step.NoMac else Step.TypeCode) }
    var entry by rememberSaveable(stateSaver = CodeEntry.Saver) { mutableStateOf(CodeEntry()) }
    // The code that is on its way to the Mac; empty when it was scanned.
    var sent by rememberSaveable { mutableStateOf("") }
    // Kept when the attempt fails, so that a typo can be corrected.
    var address by rememberSaveable { mutableStateOf(link.lastAddress.orEmpty()) }
    val context = LocalContext.current

    // An attempt has begun, also one from a link: whatever comes next starts from the first step, with empty boxes.
    LaunchedEffect(state) {
        if (state is LinkState.Searching) {
            step = Step.TypeCode
            entry = CodeEntry()
        }
    }

    fun pair() {
        sent = entry.text
        // A Mac nearby can refuse the code before a frame has shown that it was searched for.
        if (link.pairAt(address.trim(), entry.text)) entry = CodeEntry()
    }

    fun scan() {
        step = Step.Scan
        if (!state.asksForCode) link.cancel()
    }

    fun typeCode() {
        step = Step.TypeCode
        entry = CodeEntry()
        if (!state.asksForCode) link.cancel()
    }

    @Composable
    fun CodePage(refusal: Refusal? = null) = EnterCodeScreen(
        address = address,
        // A whole link in the field is a link all the same.
        onAddress = { typed -> pairLinkIn(typed).let { if (it.isEmpty()) address = typed else onLink(it) } },
        entry = entry,
        onEntry = { entry = it },
        onPair = ::pair,
        onScan = ::scan,
        onPaste = { onLink(context.copiedPairLink()) },
        refusal = refusal,
    )

    AnimatedContent(
        targetState = Shown(state, step),
        transitionSpec = { fadeIn(tween(220)) togetherWith fadeOut(tween(140)) },
        contentKey = Shown::screen,
        label = "pairing",
    ) { shown ->
        when (val now = shown.state) {
            LinkState.Unpaired, is LinkState.PairAgain -> when (shown.step) {
                Step.NoMac -> NoMacScreen(onPair = { step = Step.TypeCode })
                Step.Scan -> {
                    BackHandler { step = Step.TypeCode }
                    ScanRoute(
                        onCode = {
                            sent = ""
                            step = Step.TypeCode
                            onLink(it)
                        },
                        onTypeInstead = { step = Step.TypeCode },
                    )
                }
                else -> {
                    if (now is LinkState.PairAgain) {
                        BackHandler(onBack = link::cancel)
                    } else if (unpaired) {
                        BackHandler { step = Step.NoMac }
                    }
                    CodePage()
                }
            }

            is LinkState.Searching -> {
                BackHandler(onBack = link::cancel)
                SearchingScreen(now.address, onCancel = link::cancel)
            }

            LinkState.Checking -> {
                BackHandler(onBack = link::cancel)
                CheckingScreen(sent)
            }

            is LinkState.JustPaired -> {
                BackHandler(onBack = link::unpair)
                PairedScreen(now.macName, onShowTabs = link::acknowledgePaired, onBack = link::unpair)
            }

            is LinkState.Unreachable -> when {
                now.reason == Reason.WrongCode || now.reason == Reason.CodeExpired -> {
                    BackHandler(onBack = ::typeCode)
                    CodePage(Refusal(now.triesLeft))
                }
                now.reason == Reason.TooManyTries -> {
                    BackHandler(onBack = ::typeCode)
                    CodePage(Refusal(triesLeft = null, blocked = true))
                }
                now.reason == Reason.NoNetwork -> {
                    BackHandler(onBack = ::typeCode)
                    NoNetworkScreen(onRetry = link::retry, onOpenSettings = context::openNetworkSettings)
                }
                now.reason == Reason.OtherVersion -> {
                    BackHandler(onBack = ::typeCode)
                    OtherVersionScreen(onRetry = link::retry, onBack = ::typeCode)
                }
                else -> {
                    BackHandler(onBack = ::typeCode)
                    NotAnsweringScreen(
                        onBack = ::typeCode,
                        onRetry = link::retry,
                        onOpenTailscale = context::openTailscale,
                        tailscaleOff = now.reason == Reason.TailscaleOff,
                    )
                }
            }

            is LinkState.Connected, is LinkState.Reconnecting, is LinkState.VersionMismatch, is LinkState.NotKnown,
            -> Unit
        }
    }
}

/** The page to type the code on is up, unless the user chose another way. */
private val LinkState.asksForCode get() = this is LinkState.Unpaired || this is LinkState.PairAgain
