package dev.nyx.android.home

import android.content.Context
import android.text.format.DateUtils
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Divider
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Workspace
import dev.nyx.android.words.headline
import dev.nyx.android.words.inPhoneLanguage
import dev.nyx.android.words.rememberWords
import java.util.TimeZone

/** The Mac is away. What is below is how it was at [lastSeen], in Unix seconds. */
@Composable
internal fun OfflineBanner(lastSeen: Long?, now: Long, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val text = when {
        lastSeen == null -> stringResource(R.string.home_offline_unknown)
        sameDay(lastSeen, now, TimeZone.getDefault()) ->
            stringResource(R.string.home_offline_at, context.formatted(lastSeen, DateUtils.FORMAT_SHOW_TIME))
        else -> stringResource(
            R.string.home_offline_on,
            context.formatted(
                lastSeen,
                DateUtils.FORMAT_SHOW_TIME or DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH,
            ),
        )
    }
    Banner(text, Glyphs.Offline, Tone.Problem, modifier, stringResource(R.string.retry), onRetry)
}

/** The connection is still there, but nothing comes. What is below may be old. */
@Composable
internal fun NotAnswering() = Banner(stringResource(R.string.home_not_answering), Glyphs.Offline, Tone.Working, UnderBar)

private fun Context.formatted(seconds: Long, flags: Int): String =
    DateUtils.formatDateTime(inPhoneLanguage(), seconds * 1000, flags)

/** Whether two moments, in Unix seconds, fall on the same day where the phone is. */
internal fun sameDay(a: Long, b: Long, zone: TimeZone): Boolean {
    fun day(seconds: Long) = Math.floorDiv(seconds * 1000 + zone.getOffset(seconds * 1000), DateUtils.DAY_IN_MILLIS)
    return day(a) == day(b)
}

/** The Mac is connected and has no tab open that the app shows. */
@Composable
internal fun NoTabs(home: HomeView, workspace: Workspace, modifier: Modifier = Modifier) {
    val headline = headline(workspace, rememberWords())
    val window = workspace.windows.firstOrNull()?.id
    EmptyState(Glyphs.Workspace, headline.title, headline.note.orEmpty(), modifier, bottom = home.bottom) {
        NyxButton(
            if (window == null) stringResource(R.string.home_new_tab) else home.actions.newLabel,
            // A session needs a window to go to.
            { if (window == null) home.actions.newTab(NyxLink.NEW_WINDOW) else home.actions.openNew(window) },
            Modifier.fillMaxWidth(),
            enabled = home.online,
            glyph = Glyphs.Plus,
        )
    }
}

/** The app was started and the Mac does not answer, so there is nothing of it to show. */
@Composable
internal fun Unreached(home: HomeView, modifier: Modifier = Modifier) = EmptyState(
    Glyphs.Offline,
    stringResource(R.string.pair_unreachable),
    stringResource(if (home.tailscaleOff) R.string.home_tailscale_off else R.string.home_unreached_text),
    modifier,
    tone = Tone.Problem,
    bottom = home.bottom,
) {
    val tailscale = if (home.tailscaleOff) ButtonLook.Primary else ButtonLook.Outlined
    val again = if (home.tailscaleOff) ButtonLook.Outlined else ButtonLook.Primary
    NyxButton(stringResource(R.string.try_again), home.actions.retry, Modifier.fillMaxWidth(), again)
    NyxButton(stringResource(R.string.pair_open_tailscale), home.actions.openTailscale, Modifier.fillMaxWidth(), tailscale)
}

/** The Mac says that it does not know this phone. The pairing is kept until another one took its place. */
@Composable
internal fun NotKnown(home: HomeView, modifier: Modifier = Modifier) = EmptyState(
    Glyphs.Laptop,
    stringResource(R.string.home_not_known),
    stringResource(R.string.home_not_known_text),
    modifier,
    tone = Tone.Working,
    bottom = home.bottom,
) {
    NyxButton(stringResource(R.string.home_pair_again), home.actions.pairAgain, Modifier.fillMaxWidth())
    NyxButton(stringResource(R.string.try_again), home.actions.retry, Modifier.fillMaxWidth(), ButtonLook.Outlined)
}

/** NyX on the Mac and this app do not fit together. */
@Composable
internal fun UpdateNeeded(home: HomeView, versions: LinkState.VersionMismatch, modifier: Modifier = Modifier) {
    var explaining by rememberSaveable { mutableStateOf(false) }
    EmptyState(
        Glyphs.Refresh,
        stringResource(R.string.home_update),
        if (versions.neededVersion != null && versions.macVersion != null) {
            stringResource(R.string.home_update_text, versions.neededVersion, versions.macVersion)
        } else {
            stringResource(R.string.home_update_both)
        },
        modifier,
        tone = Tone.Working,
        bottom = home.bottom,
    ) {
        NyxButton(stringResource(R.string.try_again), home.actions.retry, Modifier.fillMaxWidth())
        NyxButton(
            stringResource(R.string.home_update_how),
            { explaining = true },
            Modifier.fillMaxWidth(),
            ButtonLook.Outlined,
        )
    }
    if (explaining) UpdateSheet(onDismiss = { explaining = false })
}

@Composable
private fun UpdateSheet(onDismiss: () -> Unit) = NyxSheet(onDismiss) { close ->
    Text(stringResource(R.string.home_update), Modifier.semantics { heading() }, style = NyxType.sheetTitle)
    val steps = listOf(R.string.home_update_step_get, R.string.home_update_step_restart, R.string.home_update_step_back)
    steps.forEachIndexed { index, step ->
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("${index + 1}", style = NyxType.listTitle, color = Nyx.colors.onTint)
            Text(stringResource(step), style = NyxType.body, color = Nyx.colors.muted)
        }
    }
    NyxButton(stringResource(R.string.done), { close {} }, Modifier.fillMaxWidth().padding(top = 6.dp))
}

/** Cards without their content, until the first snapshot. */
internal fun LazyListScope.skeletons() {
    for (rows in listOf(3, 2, 1)) item(key = "skeleton $rows") { SkeletonCard(rows) }
}

@Composable
private fun SkeletonCard(rows: Int) = NyxCard(Modifier.fillMaxWidth().clearAndSetSemantics {}) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(9.dp)) {
            SkeletonBar(17.dp, Modifier.fillMaxWidth(0.45f))
            SkeletonBar(12.dp, Modifier.fillMaxWidth(0.7f))
        }
        SkeletonBar(46.dp, Modifier.size(62.dp, 46.dp), corner = 10.dp)
    }
    Divider()
    repeat(rows) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            SkeletonBar(18.dp, Modifier.size(18.dp), corner = 9.dp)
            // The share is of the whole card, as if the circle were not there.
            Row(Modifier.weight(1f)) { SkeletonBar(13.dp, Modifier.fillMaxWidth((0.4f + 0.09f * row) * 1.09f)) }
        }
    }
}
