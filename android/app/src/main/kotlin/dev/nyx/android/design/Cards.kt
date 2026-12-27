package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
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

/** How many lines were added and removed: "+12 −4". A side without any is left out, and so is the whole of it. */
@Composable
fun ChangeCount(added: Int?, removed: Int?, modifier: Modifier = Modifier) {
    val (more, less) = countWords(added, removed)
    if (more == null && less == null) return
    Row(modifier, Arrangement.spacedBy(6.dp)) {
        if (more != null) Text(more, style = NyxType.count, color = Nyx.colors.good, maxLines = 1)
        if (less != null) Text(less, style = NyxType.count, color = Nyx.colors.bad, maxLines = 1)
    }
}

/** Null is not known, and 0 says nothing: a picture or an empty file has no lines that could be counted. */
internal fun countWords(added: Int?, removed: Int?): Pair<String?, String?> =
    added?.takeIf { it > 0 }?.let { "+$it" } to removed?.takeIf { it > 0 }?.let { "−$it" }
