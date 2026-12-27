package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** What an agent asks: who, since when, the question, and the ways to deal with it. The one filled card. */
@Composable
fun QuestionCard(
    title: String,
    time: String,
    question: String,
    modifier: Modifier = Modifier,
    actions: @Composable ColumnScope.() -> Unit,
) {
    val colors = Nyx.colors
    CompositionLocalProvider(LocalContentColor provides colors.onAccent) {
        Column(
            modifier
                .fillMaxWidth()
                .background(colors.accent, QuestionShape)
                .padding(start = 20.dp, end = 20.dp, top = 18.dp, bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GlyphIcon(Glyphs.Question, 19.dp, colors.onAccent)
                Text(title, Modifier.weight(1f), style = NyxType.label)
                Text(time, style = NyxType.smallMedium)
            }
            Text(question, Modifier.semantics { heading() }, style = NyxType.question)
            actions()
        }
    }
}

private val StepShape = RoundedCornerShape(14.dp)

/** One thing an agent did: an icon, a line of text, how many lines it changed. A tap shows the rest. */
@Composable
fun StepCard(
    glyph: Glyph,
    text: String,
    modifier: Modifier = Modifier,
    added: Int? = null,
    removed: Int? = null,
    onClick: (() -> Unit)? = null,
) {
    val colors = Nyx.colors
    Row(
        modifier
            .fillMaxWidth()
            .clip(StepShape)
            .background(colors.card)
            .border(1.dp, colors.line, StepShape)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .heightIn(min = 46.dp)
            .padding(start = 15.dp, end = 13.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(glyph, 19.dp, colors.muted)
        Text(text, Modifier.weight(1f), style = NyxType.step, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (added != null || removed != null) ChangeCount(added ?: 0, removed ?: 0)
        if (onClick != null) GlyphIcon(Glyphs.Forward, 15.dp, colors.muted)
    }
}

/** How many lines were added and removed. */
@Composable
fun ChangeCount(added: Int, removed: Int, modifier: Modifier = Modifier) {
    Row(modifier, Arrangement.spacedBy(6.dp)) {
        Text("+$added", style = NyxType.count, color = Nyx.colors.good)
        Text("−$removed", style = NyxType.count, color = Nyx.colors.bad)
    }
}
