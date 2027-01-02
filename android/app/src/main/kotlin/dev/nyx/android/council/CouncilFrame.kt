package dev.nyx.android.council

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.HoldButton
import dev.nyx.android.design.HoldWords
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.design.described
import dev.nyx.android.home.MacStatus
import dev.nyx.android.home.OfflineBanner
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.settings.PageBar
import dev.nyx.android.settings.SettingsColumn
import dev.nyx.android.words.rememberWords

/** What every page of a Council has around it. Times are in Unix seconds. */
class Around(
    val macName: String,
    val online: Boolean,
    val lastSeen: Long?,
    val now: Long,
    val bottom: Dp,
    val back: () -> Unit,
    val reconnect: () -> Unit,
    val openSettings: () -> Unit,
)

/** The bar, and under it what is not as usual. [view] stands in the page only to say why nothing can be done. */
@Composable
internal fun CouncilFrame(
    title: String,
    around: Around,
    view: Loaded<CouncilView>,
    said: String?,
    hush: () -> Unit,
    content: @Composable ColumnScope.(CouncilView) -> Unit,
) = Column(Modifier.fillMaxSize()) {
    PageBar(title, around.back) { MacStatus(around.macName, around.online, around.openSettings, Modifier.weight(1f), Alignment.End) }
    if (!around.online) OfflineBanner(around.lastSeen, around.now, around.reconnect, UnderBar)
    if (said != null) Banner(said, Glyphs.Risk, Tone.Working, UnderBar, stringResource(R.string.council_seen), hush)
    when {
        view is Loaded.Ready -> content(view.value)
        view is Loaded.Failed -> EmptyState(Glyphs.Agents, stringResource(R.string.council_unreadable), view.message, tone = Tone.Problem, bottom = around.bottom) {
            NyxButton(stringResource(R.string.back), around.back, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
        !around.online -> EmptyState(Glyphs.Agents, stringResource(R.string.council_unread), stringResource(R.string.council_unread_text), tone = Tone.Quiet, bottom = around.bottom)
        else -> Reading(around.bottom)
    }
}

@Composable
private fun Reading(bottom: Dp) = SettingsColumn(bottom, 14.dp) {
    val reading = stringResource(R.string.council_reading)
    NyxCard(Modifier.fillMaxWidth().described(reading), spacing = 18.dp, padding = 20.dp) { repeat(4) { SkeletonBar(14.dp, Modifier.fillMaxWidth()) } }
    NyxCard(Modifier.fillMaxWidth(), spacing = 18.dp, padding = 20.dp) { repeat(2) { SkeletonBar(14.dp, Modifier.fillMaxWidth()) } }
}

/** What can be done with a [CouncilTap]. */
class TapActions(val again: (CouncilTap) -> Unit, val letGo: (CouncilTap) -> Unit)

/** What was done here and has no answer. Nothing of it is sent again before the person wants it. */
@Composable
internal fun TapCard(tap: CouncilTap, view: CouncilView?, online: Boolean, busy: Boolean, actions: TapActions, modifier: Modifier = Modifier) = NyxCard(modifier.fillMaxWidth()) {
    val words = rememberWords()
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(actLine(tap.what, view, words), style = NyxType.cardTitle)
        Text(tapState(tap.state, words), style = NyxType.small, color = Nyx.colors.muted)
    }
    if (tap.canGoAgain) {
        val ready = online && !busy
        if (binds(tap.what)) {
            val again = HoldWords(stringResource(R.string.council_hold_again), stringResource(R.string.council_send_again), stringResource(R.string.council_confirm))
            HoldButton(tap.op, again, { actions.again(tap) }, enabled = ready, why = stringResource(R.string.council_mac_away).takeIf { !online })
        } else {
            NyxButton(stringResource(R.string.council_send_again), { actions.again(tap) }, Modifier.fillMaxWidth(), enabled = ready)
        }
    }
    if (tap.state != CouncilTap.State.Sent) NyxButton(stringResource(R.string.council_let_go), { actions.letGo(tap) }, Modifier.fillMaxWidth(), ButtonLook.Text)
}
