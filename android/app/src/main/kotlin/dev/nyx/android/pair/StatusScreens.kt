package dev.nyx.android.pair

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.Tone

/** The Mac was unpaired: nothing to show until another one is paired. */
@Composable
fun NoMacScreen(onPair: () -> Unit) = PairPaper {
    EmptyState(
        Glyphs.Laptop,
        stringResource(R.string.pair_none),
        stringResource(R.string.pair_none_text),
        Modifier.padding(top = 56.dp),
        bottom = gestureBar(),
    ) { NyxButton(stringResource(R.string.pair_a_mac), onPair, Modifier.fillMaxWidth()) }
}

/** The phone itself has no network, so there is no telling whether the Mac is there. */
@Composable
fun NoNetworkScreen(onRetry: () -> Unit, onOpenSettings: () -> Unit) = PairPaper {
    EmptyState(
        Glyphs.Offline,
        stringResource(R.string.pair_no_network),
        stringResource(R.string.pair_no_network_text),
        Modifier.padding(top = 56.dp),
        tone = Tone.Working,
        bottom = gestureBar(),
    ) {
        NyxButton(stringResource(R.string.try_again), onRetry, Modifier.fillMaxWidth())
        NyxButton(
            stringResource(R.string.pair_network_settings),
            onOpenSettings,
            Modifier.fillMaxWidth(),
            ButtonLook.Outlined,
        )
    }
}

/** NyX on the Mac speaks another version of the remote than this app. */
@Composable
fun OtherVersionScreen(onRetry: () -> Unit, onBack: () -> Unit) = PairPaper {
    EmptyState(
        Glyphs.Refresh,
        stringResource(R.string.home_update),
        stringResource(R.string.home_update_both),
        Modifier.padding(top = 56.dp),
        tone = Tone.Working,
        bottom = gestureBar(),
    ) { NyxButton(stringResource(R.string.try_again), onRetry, Modifier.fillMaxWidth()) }
    BackBar(onBack)
}

/** The design counts the 24 dp of a gesture bar as part of the page. Three buttons take more. */
@Composable
private fun gestureBar(): Dp =
    (WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() - 24.dp).coerceAtLeast(0.dp)

@Composable
fun SearchingScreen(address: String?, onCancel: () -> Unit) = MessagePage(
    onBack = onCancel,
    headline = if (address == null) {
        stringResource(R.string.pair_searching)
    } else {
        stringResource(R.string.pair_searching_at, address)
    },
    message = stringResource(R.string.pair_searching_text),
    picture = { DevicesPicture(Meeting.Searching) },
    actions = { NyxButton(stringResource(R.string.cancel), onCancel, Modifier.fillMaxWidth(), ButtonLook.Outlined) },
)

@Composable
fun PairedScreen(macName: String, onShowTabs: () -> Unit, onBack: () -> Unit) = MessagePage(
    onBack = onBack,
    headline = stringResource(R.string.pair_done, macName),
    message = stringResource(R.string.pair_done_text),
    picture = { DevicesPicture(Meeting.Met) },
    actions = { NyxButton(stringResource(R.string.pair_show_tabs), onShowTabs, Modifier.fillMaxWidth()) },
)
