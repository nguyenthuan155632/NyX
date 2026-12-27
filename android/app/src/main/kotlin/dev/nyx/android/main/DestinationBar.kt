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
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.indication
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RailWidth

/** The destinations at the bottom of a narrow screen. [waiting] is how many agents wait for an answer. */
@Composable
fun DestinationBar(selected: Destination, waiting: Int, onSelect: (Destination) -> Unit) {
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
                DestinationItem(destination, destination == selected, waiting, onSelect, Modifier.weight(1f))
            }
        }
    }
}

/** The same destinations at the side of a wide screen. */
@Composable
fun DestinationRail(selected: Destination, waiting: Int, onSelect: (Destination) -> Unit) {
    val colors = Nyx.colors
    Row(Modifier.fillMaxHeight().background(colors.background)) {
        Column(
            Modifier
                .width(RailWidth - 1.dp)
                .fillMaxHeight()
                .verticalScroll(rememberScrollState())
                .selectableGroup()
                .padding(vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for (destination in Destination.entries) {
                DestinationItem(destination, destination == selected, waiting, onSelect, Modifier.fillMaxWidth())
            }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(colors.line))
    }
}

@Composable
private fun DestinationItem(
    destination: Destination,
    selected: Boolean,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    modifier: Modifier,
) {
    val colors = Nyx.colors
    val badge = if (destination == Destination.Workspace) waiting else 0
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
            .semantics { if (badge > 0) stateDescription = "$badge waiting" }
            .padding(top = 12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier
                .size(64.dp, 32.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(if (selected) colors.tint else colors.background)
                .indication(interactions, ripple(color = colors.onTint)),
            contentAlignment = Alignment.Center,
        ) {
            GlyphIcon(destination.glyph, 23.dp, if (selected) colors.onTint else colors.muted)
            if (badge > 0) Badge(badge, Modifier.align(Alignment.TopEnd).offset(x = (-10).dp, y = 2.dp))
        }
        FixedSizeText {
            Text(
                destination.label,
                style = if (selected) NyxType.destinationSelected else NyxType.destination,
                color = if (selected) colors.ink else colors.muted,
                textAlign = TextAlign.Center,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun Badge(count: Int, modifier: Modifier) {
    Box(
        modifier
            .sizeIn(minWidth = 18.dp, minHeight = 18.dp)
            .background(Nyx.colors.accent, CircleShape)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        FixedSizeText { Text("$count", style = NyxType.badge, color = Nyx.colors.onAccent) }
    }
}

/** Four labels share the width of the screen, so they grow with the font size only as far as they fit. */
@Composable
private fun FixedSizeText(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(1.3f)),
        content = content,
    )
}
