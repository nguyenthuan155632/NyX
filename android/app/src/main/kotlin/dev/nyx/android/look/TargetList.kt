package dev.nyx.android.look

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Tone
import dev.nyx.android.design.described
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.Workspace
import dev.nyx.android.words.rememberWords

/** Everything on the Mac that can be looked at, on a page of its own. */
@Composable
fun LookListPage(
    offers: Loaded<List<LookOffer>>,
    workspace: Workspace?,
    bottom: Dp,
    onBack: () -> Unit,
    onRetry: () -> Unit,
    onOpen: (LookTarget) -> Unit,
) = Column(Modifier.fillMaxSize()) {
    BackBar(onBack) { Text(stringResource(R.string.look_at_mac), Modifier.semantics { heading() }, style = NyxType.barTitle) }
    val none = offers is Loaded.Ready && offers.value.isEmpty()
    if (offers is Loaded.Failed || none) {
        EmptyState(
            Glyphs.Read,
            stringResource(if (none) R.string.look_none else R.string.look_unreadable),
            (offers as? Loaded.Failed)?.message ?: stringResource(R.string.look_none_text),
            tone = if (none) Tone.Quiet else Tone.Problem,
            bottom = bottom,
        ) { NyxButton(stringResource(R.string.try_again), onRetry, Modifier.fillMaxWidth()) }
        return@Column
    }
    Column(
        Modifier
            .align(Alignment.CenterHorizontally)
            .widthIn(max = 640.dp)
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp + bottom),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            stringResource(R.string.look_list_text),
            Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
            style = NyxType.note,
            color = Nyx.colors.muted,
        )
        if (offers is Loaded.Ready) Targets(offers.value, workspace, null, onOpen) else Skeletons()
    }
}

/** The same over a picture, to look at something else. */
@Composable
fun TargetSheet(
    offers: Loaded<List<LookOffer>>,
    workspace: Workspace?,
    current: LookTarget,
    onOpen: (LookTarget) -> Unit,
    onDismiss: () -> Unit,
) = NyxSheet(onDismiss, stringResource(R.string.look_pick)) { close ->
    when (offers) {
        is Loaded.Ready -> Targets(offers.value, workspace, current) { target -> close { onOpen(target) } }
        is Loaded.Failed -> Text(offers.message, style = NyxType.note, color = Nyx.colors.muted)
        Loaded.Loading -> Skeletons()
    }
}

@Composable
private fun Targets(offers: List<LookOffer>, workspace: Workspace?, current: LookTarget?, onOpen: (LookTarget) -> Unit) {
    val words = rememberWords()
    for (group in lookGroups(offers)) {
        Column {
            SectionTitle(stringResource(group.title))
            ListCard {
                group.offers.forEachIndexed { index, offer ->
                    if (index > 0) RowDivider(afterGlyph = true)
                    val here = offer.target == current
                    ListRow(
                        lookName(offer.target, offer, workspace, words),
                        note = lookNote(offer, workspace, words),
                        glyph = offer.glyph,
                        onClick = { onOpen(offer.target) },
                        trailing = {
                            if (here) {
                                GlyphIcon(Glyphs.Tick, 18.dp, Nyx.colors.accent, description = stringResource(R.string.look_here))
                            } else {
                                GlyphIcon(Glyphs.Forward, 17.dp, Nyx.colors.muted)
                            }
                        },
                    )
                }
            }
        }
    }
}

private val LookOffer.glyph: Glyph
    get() = when {
        isWeb -> Glyphs.Globe
        target.kind == LookTarget.Kind.Screen -> Glyphs.Laptop
        target.kind == LookTarget.Kind.Window -> Glyphs.Workspace
        else -> Glyphs.Prompt
    }

@Composable
private fun Skeletons() = Column(Modifier.described(stringResource(R.string.look_reading)), Arrangement.spacedBy(8.dp)) {
    repeat(3) { SkeletonBar(68.dp, Modifier.fillMaxWidth(), corner = 20.dp) }
}
