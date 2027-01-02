package dev.nyx.android.usage

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Meter
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.home.tabs.programName
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.UsageWindow
import dev.nyx.android.words.rememberWords

/** From here on the bar says that it is much. */
internal const val MUCH = 70

/** And from here on, that it is nearly all. */
internal const val NEARLY_ALL = 90

/** The percentage stands beside it: in some themes two of these are the same colour. */
internal fun NyxColors.ofUsage(percent: Int): Color = when {
    percent >= NEARLY_ALL -> bad
    percent >= MUCH -> busy
    else -> good
}

/** One agent: its name and how new this is, and a card with its limits and with what is wrong. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ProgramSection(program: ProgramUsage, now: Long) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val words = rememberWords()
    val muted = Nyx.colors.muted
    // With a large font the time goes below the name.
    FlowRow(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
        SectionTitle(programName(program.program, words))
        program.updated(now, words)?.let { Text(it, Modifier.padding(4.dp), style = NyxType.small, color = muted) }
    }
    NyxCard(Modifier.fillMaxWidth(), spacing = 14.dp) {
        program.planName(words)?.let { Text(it, style = NyxType.listTitle) }
        program.error?.let { Problem(it) }
        if (program.windows.isNotEmpty()) Windows(program.windows, now)
        if (program.isFromStatusLine && program.windows.isNotEmpty()) {
            Text(stringResource(R.string.usage_from_status), style = NyxType.listNote, color = muted)
        }
        if (program.windows.isEmpty() && program.error == null) {
            Text(stringResource(R.string.usage_nothing_known), style = NyxType.listNote, color = muted)
        }
    }
}

@Composable
private fun Problem(why: String) = Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
    GlyphIcon(Glyphs.Risk, 19.dp, Nyx.colors.bad)
    Text(why, Modifier.weight(1f), style = NyxType.listNote, color = Nyx.colors.bad)
}

/** The bars begin and end at the same places, whatever stands beside them. A name that leaves too little of them stands above. */
@Composable
private fun Windows(windows: List<UsageWindow>, now: Long) = BoxWithConstraints {
    val words = rememberWords()
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    fun width(text: String): Dp = with(density) { measurer.measure(text, NyxType.listTitle).size.width.toDp() } + 1.dp
    val names = windows.map { width(it.name(words)) }
    val most = maxWidth * 0.3f
    val beside = names.filter { it <= most }.maxOrNull() ?: 0.dp
    val percent = windows.maxOf { width(it.percent(now, words)) }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        windows.forEachIndexed { index, window -> WindowRow(window, now, beside, above = names[index] > most, percent) }
    }
}

@Composable
private fun WindowRow(window: UsageWindow, now: Long, nameWidth: Dp, above: Boolean, percentWidth: Dp) {
    val words = rememberWords()
    val notes = listOfNotNull(window.resets(now, words), window.age(now, words))
    val aloud = (listOf(window.aloud(now, words)) + notes).joinToString(". ")
    val start = if (nameWidth > 0.dp) nameWidth + GAP else 0.dp
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = aloud }, Arrangement.spacedBy(2.dp)) {
        if (above) Text(window.name(words), style = NyxType.listTitle)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(start)) { if (!above) Text(window.name(words), style = NyxType.listTitle) }
            val percent = if (window.isOver(now)) 0 else window.usedPct
            Meter(percent / 100f, Modifier.weight(1f), Nyx.colors.ofUsage(percent))
            Text(window.percent(now, words), Modifier.padding(start = GAP).width(percentWidth), style = NyxType.listTitle, textAlign = TextAlign.End)
        }
        notes.forEach { Text(it, Modifier.padding(start = start), style = NyxType.listNote, color = Nyx.colors.muted) }
    }
}

private val GAP = 12.dp
