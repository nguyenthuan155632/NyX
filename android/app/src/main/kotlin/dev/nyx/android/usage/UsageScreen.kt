package dev.nyx.android.usage

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.RefreshButton
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.design.described
import dev.nyx.android.home.MacStatus
import dev.nyx.android.home.OfflineBanner
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Usage
import dev.nyx.android.settings.PageBar
import dev.nyx.android.settings.SettingsColumn

/** What the page shows. [now] and [lastSeen], when the link dropped, are in Unix seconds. */
class UsageView(
    val macName: String,
    val online: Boolean,
    val lastSeen: Long?,
    val usage: Loaded<Usage>,
    /** An answer is on its way. */
    val busy: Boolean,
    /** Why there is nothing newer than [usage]. */
    val refused: String?,
    val now: Long,
    /** By how many seconds the clock of the Mac is ahead of [now]. All times in [usage] are by that clock. */
    val ahead: Long = 0,
)

class UsageActions(
    val back: () -> Unit,
    val refresh: () -> Unit,
    /** After nothing could be read. */
    val tryAgain: () -> Unit,
    /** To reach the Mac. */
    val reconnect: () -> Unit,
    val openSettings: () -> Unit,
)

/** How much of its limits each agent has used. */
@Composable
fun UsageScreen(view: UsageView, bottom: Dp, actions: UsageActions) = Column(Modifier.fillMaxSize()) {
    PageBar(stringResource(R.string.usage_title), actions.back) {
        MacStatus(view.macName, view.online, actions.openSettings, Modifier.weight(1f), Alignment.End)
        val checking = stringResource(R.string.look_checking)
        RefreshButton(
            view.busy,
            stringResource(R.string.usage_refresh),
            actions.refresh,
            if (view.busy) Modifier.semantics { stateDescription = checking } else Modifier,
            enabled = view.online && !view.busy,
        )
    }
    val usage = view.usage
    when {
        !view.online && usage is Loaded.Ready -> OfflineBanner(view.lastSeen, view.now, actions.reconnect, UnderBar)
        !view.online -> Banner(stringResource(R.string.home_offline), Glyphs.Offline, Tone.Problem, UnderBar, stringResource(R.string.retry), actions.reconnect)
        view.refused != null -> Banner(view.refused, Glyphs.Risk, Tone.Working, UnderBar)
    }
    when {
        usage is Loaded.Ready && usage.value.programs.isEmpty() ->
            EmptyState(Glyphs.Gauge, stringResource(R.string.usage_none), stringResource(R.string.usage_none_text), tone = Tone.Quiet, bottom = bottom)
        usage is Loaded.Ready -> SettingsColumn(bottom, 18.dp) { usage.value.programs.forEach { ProgramSection(it, view.now + view.ahead) } }
        !view.online ->
            EmptyState(Glyphs.Gauge, stringResource(R.string.usage_unread), stringResource(R.string.usage_unread_text), tone = Tone.Quiet, bottom = bottom)
        usage is Loaded.Failed ->
            EmptyState(Glyphs.Risk, stringResource(R.string.usage_unreadable), usage.message, tone = Tone.Problem, bottom = bottom) {
                NyxButton(stringResource(R.string.try_again), actions.tryAgain, Modifier.fillMaxWidth(), ButtonLook.Outlined)
            }
        else -> Reading(bottom)
    }
}

/** In the shape of two agents. */
@Composable
private fun Reading(bottom: Dp) = SettingsColumn(bottom, 18.dp) {
    val reading = stringResource(R.string.usage_reading)
    repeat(2) { agent ->
        Column(if (agent == 0) Modifier.described(reading) else Modifier, Arrangement.spacedBy(12.dp)) {
            SkeletonBar(14.dp, Modifier.width(110.dp))
            NyxCard(Modifier.fillMaxWidth(), spacing = 24.dp, padding = 20.dp) { repeat(2) { SkeletonBar(14.dp, Modifier.fillMaxWidth()) } }
        }
    }
}
