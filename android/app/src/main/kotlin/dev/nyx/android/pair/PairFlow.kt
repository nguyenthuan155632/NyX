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
private enum class Step { NoMac, TypeCode, Scan, Address }

private data class Shown(val state: LinkState, val step: Step) {
    /** The step only matters where the user can choose one. */
    val screen: Any get() = if (state is LinkState.Unpaired || state is LinkState.Unreachable) this else state
}

/**
 * Everything before the workspace. [state] is any state but connected. After a Mac was unpaired the flow starts
 * with saying so ([unpaired]) instead of with the welcome.
 */
@Composable
fun PairFlow(link: NyxLink, state: LinkState, unpaired: Boolean = false) {
    var step by rememberSaveable { mutableStateOf(if (unpaired) Step.NoMac else Step.TypeCode) }
    var entry by rememberSaveable(stateSaver = CodeEntry.Saver) { mutableStateOf(CodeEntry()) }
    // The code that is on its way to the Mac; empty when it was scanned.
    var sent by rememberSaveable { mutableStateOf("") }
    // Kept when the attempt fails, so that a typo can be corrected.
    var address by rememberSaveable { mutableStateOf("") }
    val context = LocalContext.current

    // An attempt has begun: whatever comes next starts from the first step, with empty boxes.
    LaunchedEffect(state) {
        if (state is LinkState.Searching) {
            step = Step.TypeCode
            entry = CodeEntry()
        }
    }

    fun pair() {
        sent = entry.text
        link.pair(entry.text)
    }

    fun scan() {
        step = Step.Scan
        if (state !is LinkState.Unpaired) link.cancel()
    }

    fun typeCode() {
        step = Step.TypeCode
        entry = CodeEntry()
        if (state !is LinkState.Unpaired) link.cancel()
    }

    AnimatedContent(
        targetState = Shown(state, step),
        transitionSpec = { fadeIn(tween(220)) togetherWith fadeOut(tween(140)) },
        contentKey = Shown::screen,
        label = "pairing",
    ) { shown ->
        when (val now = shown.state) {
            LinkState.Unpaired -> when (shown.step) {
                Step.NoMac -> NoMacScreen(onPair = { step = Step.TypeCode })
                Step.Scan -> {
                    BackHandler { step = Step.TypeCode }
                    ScanRoute(
                        onCode = {
                            sent = ""
                            link.pairScanned(it)
                        },
                        onTypeInstead = { step = Step.TypeCode },
                    )
                }
                else -> {
                    if (unpaired) BackHandler { step = Step.NoMac }
                    EnterCodeScreen(entry, onEntry = { entry = it }, onPair = ::pair, onScan = ::scan)
                }
            }

            LinkState.Searching -> {
                BackHandler(onBack = link::cancel)
                SearchingScreen(onCancel = link::cancel)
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
                    EnterCodeScreen(
                        entry = entry,
                        onEntry = { entry = it },
                        onPair = ::pair,
                        onScan = ::scan,
                        refusal = Refusal(now.triesLeft),
                    )
                }
                now.reason == Reason.NoNetwork -> {
                    BackHandler(onBack = ::typeCode)
                    NoNetworkScreen(onRetry = link::retry, onOpenSettings = context::openNetworkSettings)
                }
                shown.step == Step.Address -> {
                    val back = {
                        step = Step.TypeCode
                        entry = CodeEntry()
                    }
                    BackHandler(onBack = back)
                    AddressScreen(
                        address = address,
                        onAddress = { address = it },
                        entry = entry,
                        onEntry = { entry = it },
                        onPair = {
                            sent = entry.text
                            link.pairAt(address.trim(), entry.text)
                        },
                        onBack = back,
                    )
                }
                else -> {
                    BackHandler(onBack = ::typeCode)
                    NotAnsweringScreen(
                        onBack = ::typeCode,
                        onRetry = link::retry,
                        onOpenTailscale = context::openTailscale,
                        onEnterAddress = { step = Step.Address },
                    )
                }
            }

            is LinkState.Connected, is LinkState.Reconnecting, is LinkState.VersionMismatch -> Unit
        }
    }
}
