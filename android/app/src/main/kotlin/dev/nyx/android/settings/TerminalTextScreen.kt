package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.words.rememberWords
import kotlin.math.roundToInt

@Composable
fun TerminalTextScreen(
    text: TerminalText,
    bottom: Dp,
    onBack: () -> Unit,
    onChange: ((TerminalText) -> TerminalText) -> Unit,
) = SettingsPage(stringResource(R.string.settings_terminal_text), bottom, onBack, spacing = 16.dp) {
    TerminalPreview(text)
    SizeCard(text) { size -> onChange { it.copy(size = size) } }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.settings_colours), Modifier.padding(horizontal = 4.dp), style = NyxType.label, color = Nyx.colors.muted)
        ColoursChoice(text.colours) { colours -> onChange { it.copy(colours = colours) } }
    }
    SettingsGroup(stringResource(R.string.settings_font), Modifier.selectableGroup()) {
        for (font in TerminalFont.entries) {
            if (font.ordinal > 0) RowDivider()
            ChoiceRow(stringResource(font.label), chosen = font == text.font) { onChange { it.copy(font = font) } }
        }
    }
}

@Composable
private fun SizeCard(text: TerminalText, onSize: (Float) -> Unit) = NyxCard(Modifier.fillMaxWidth(), spacing = 8.dp) {
    val density = LocalDensity.current
    val width = with(density) { LocalWindowInfo.current.containerSize.width.toDp().value }
    val columns = columns(width, text.size, density.fontScale)
    val measure = stringResource(
        R.string.settings_size_measure,
        points(text.size, rememberWords()),
        pluralStringResource(R.plurals.terminal_columns, columns, columns),
    )
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(R.string.settings_size), Modifier.weight(1f), style = NyxType.listTitle)
        Text(measure, style = NyxType.path.copy(fontSize = 13.5.sp, lineHeight = 20.sp), color = Nyx.colors.muted)
    }
    SizeSlider(text.size, measure, onSize)
    Text(stringResource(R.string.settings_pinch), style = NyxType.small, color = Nyx.colors.muted)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SizeSlider(size: Float, measure: String, onSize: (Float) -> Unit) {
    val colors = Nyx.colors
    val name = stringResource(R.string.settings_text_size)
    val range = TerminalText.Smallest..TerminalText.Largest
    Slider(
        value = size,
        onValueChange = { onSize((it / TerminalText.Step).roundToInt() * TerminalText.Step) },
        modifier = Modifier.fillMaxWidth().semantics {
            contentDescription = name
            stateDescription = measure
        },
        valueRange = range,
        steps = ((range.endInclusive - range.start) / TerminalText.Step).toInt() - 1,
        thumb = { Box(Modifier.size(20.dp).background(colors.accent, CircleShape)) },
        track = { slider ->
            val share = (slider.value - range.start) / (range.endInclusive - range.start)
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(8.dp)
                    .clip(CircleShape)
                    .background(colors.sunken)
                    .border(1.dp, colors.line, CircleShape),
            ) { Box(Modifier.fillMaxWidth(share).height(8.dp).background(colors.accent, CircleShape)) }
        },
    )
}

@Composable
private fun ColoursChoice(chosen: TerminalColours, onChoose: (TerminalColours) -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.sunken, RoundedCornerShape(16.dp))
            .selectableGroup()
            .padding(4.dp),
    ) {
        for (choice in TerminalColours.entries) {
            val on = choice == chosen
            val shape = RoundedCornerShape(12.dp)
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .clip(shape)
                    .then(if (on) Modifier.background(colors.card).border(1.dp, colors.line, shape) else Modifier)
                    .selectable(on, role = Role.RadioButton, onClick = { onChoose(choice) })
                    .padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    stringResource(choice.label),
                    style = NyxType.button.copy(fontSize = 15.sp),
                    color = if (on) colors.ink else colors.muted,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

