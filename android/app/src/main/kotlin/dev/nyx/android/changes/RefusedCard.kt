package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.diff.DiffType
import dev.nyx.android.link.GitRefusal

/** Git or a hook did not take the commit: what it printed, and what can be done. */
@Composable
fun RefusedCard(
    refusal: GitRefusal,
    agent: String?,
    enabled: Boolean,
    onMend: () -> Unit,
    onAgain: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = Nyx.colors
    NyxCard(modifier.fillMaxWidth(), spacing = 10.dp) {
        Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphIcon(Glyphs.CrossSmall, 19.dp, colors.bad)
            Text(stringResource(R.string.changes_refused), Modifier.semantics { heading() }, style = DiffType.groupTitle)
        }
        Text(stringResource(R.string.changes_refused_text, refusal.what), style = DiffType.count, color = colors.muted)
        if (refusal.words.isNotBlank()) {
            SelectionContainer {
                Text(
                    printed(refusal.words),
                    Modifier
                        .fillMaxWidth()
                        .heightIn(max = 220.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(TerminalColors.Dark.background)
                        .verticalScroll(rememberScrollState())
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    style = DiffType.printed,
                    color = TerminalColors.Dark.foreground,
                    softWrap = false,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (agent != null) {
                NyxButton(
                    stringResource(R.string.changes_ask_fix, agent),
                    onMend,
                    Modifier.weight(1f),
                    ButtonLook.Outlined,
                    ButtonSize.Small,
                    enabled,
                    inset = 8.dp,
                )
            }
            NyxButton(stringResource(R.string.try_again), onAgain, Modifier.weight(1f), size = ButtonSize.Small, enabled = enabled)
        }
    }
}
