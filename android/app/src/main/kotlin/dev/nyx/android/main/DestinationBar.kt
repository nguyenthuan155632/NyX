package dev.nyx.android.main

import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.indication
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.debug.debugMenuGesture
import dev.nyx.android.design.CappedFontScale
import dev.nyx.android.design.CountBadge
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RailWidth

/** The destinations at the bottom of a narrow screen. [waiting] is how many agents wait for an answer, [findings] how many are left. */
@Composable
fun DestinationBar(selected: Destination, waiting: Int, onSelect: (Destination) -> Unit, findings: Int = 0) {
    val system = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    Column(Modifier.background(Nyx.colors.background)) {
        Divider()
        Row(
            Modifier
                .fillMaxWidth()
                .selectableGroup()
                .padding(start = 8.dp, end = 8.dp, bottom = (system + 2.dp).coerceAtLeast(12.dp)),
        ) {
            for (destination in Destination.entries) {
                DestinationItem(destination, destination == selected, waiting, onSelect, Modifier.weight(1f), findings)
            }
        }
    }
}

/** The same destinations at the side of a wide screen, under the mark of the app. */
@Composable
fun DestinationRail(
    selected: Destination,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    findings: Int = 0,
    width: Dp = RailWidth,
) {
    Column(
        Modifier
            .width(width)
            .fillMaxHeight()
            .background(Nyx.colors.background)
            .verticalScroll(rememberScrollState())
            .selectableGroup()
            .padding(vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Logo(28.dp, Modifier.padding(bottom = 18.dp).debugMenuGesture())
        for (destination in Destination.entries) {
            DestinationItem(destination, destination == selected, waiting, onSelect, Modifier.fillMaxWidth(), findings, rail = true)
        }
    }
}

@Composable
private fun DestinationItem(
    destination: Destination,
    selected: Boolean,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    modifier: Modifier,
    findings: Int,
    rail: Boolean = false,
) {
    val colors = Nyx.colors
    // On their own page in a rail the waiting agents and the findings are in sight.
    val badge = when {
        rail && selected -> 0
        destination == Destination.Workspace -> waiting
        destination == Destination.Findings -> findings
        else -> 0
    }
    val badgeText = stringResource(
        if (destination == Destination.Findings) R.string.main_findings_left else R.string.main_waiting,
        badge,
    )
    val interactions = remember { MutableInteractionSource() }
    Column(
        modifier
            .selectable(
                selected = selected,
                interactionSource = interactions,
                indication = null,
                role = Role.Tab,
                onClick = { onSelect(destination) },
            )
            .semantics { if (badge > 0) stateDescription = badgeText }
            .then(if (rail) Modifier.heightIn(min = 52.dp) else Modifier.padding(top = 12.dp)),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box {
            Box(
                Modifier
                    .size(if (rail) 56.dp else 64.dp, 32.dp)
                    .clip(RoundedCornerShape(16.dp))
                    .background(if (selected) colors.tint else colors.background)
                    .indication(interactions, ripple(color = colors.onTint)),
                contentAlignment = Alignment.Center,
            ) {
                GlyphIcon(destination.glyph, 23.dp, if (selected) colors.onTint else colors.muted)
            }
            if (badge > 0) CountBadge(
                badge,
                // A long number grows away from the icon, and out of the shape behind it.
                Modifier.align(Alignment.TopEnd).offset(x = (-10).dp, y = 2.dp).width(18.dp).wrapContentWidth(Alignment.Start, unbounded = true),
            )
        }
        CappedFontScale {
            Text(
                stringResource(destination.label),
                style = if (selected) NyxType.destinationSelected else NyxType.destination,
                color = if (selected) colors.ink else colors.muted,
                textAlign = TextAlign.Center,
                maxLines = 1,
            )
        }
    }
}
