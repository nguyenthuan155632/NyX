package dev.nyx.android.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSwitch
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SectionTitle

private val PageWidth = 640.dp

/** A page that was opened from the settings: a back arrow, its [title], and [content] that scrolls. */
@Composable
internal fun SettingsPage(
    title: String,
    bottom: Dp,
    onBack: () -> Unit,
    spacing: Dp = 14.dp,
    content: @Composable ColumnScope.() -> Unit,
) = Column(Modifier.fillMaxSize()) {
    PageBar(title, onBack)
    SettingsColumn(bottom, spacing, content = content)
}

@Composable
internal fun PageBar(title: String, onBack: () -> Unit, end: @Composable RowScope.() -> Unit = {}) = BackBar(onBack, Modifier.padding(vertical = 2.dp)) {
    Text(
        title,
        Modifier.padding(start = 4.dp).semantics { heading() },
        style = NyxType.barTitle,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
    end()
}

@Composable
internal fun SettingsColumn(bottom: Dp, spacing: Dp, top: Dp = 4.dp, content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier
                .widthIn(max = PageWidth)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, top = top, bottom = 16.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(spacing),
            content = content,
        )
    }
}

/** Rows on one card, under a [title]. */
@Composable
internal fun SettingsGroup(
    title: String?,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    if (title != null) SectionTitle(title)
    ListCard(modifier, content)
}

/** One of several, with a tick on the [chosen] one and a [sample] of it before that. Put them in a `selectableGroup`. */
@Composable
internal fun ChoiceRow(title: String, note: String? = null, chosen: Boolean, sample: @Composable () -> Unit = {}, onChoose: () -> Unit) = ListRow(
    title,
    Modifier.selectable(chosen, role = Role.RadioButton, onClick = onChoose),
    note,
) {
    sample()
    Box(Modifier.size(22.dp)) {
        if (chosen) GlyphIcon(Glyphs.Done, 22.dp, Nyx.colors.onTint)
    }
}

/** The whole row turns the switch. */
@Composable
internal fun SwitchRow(title: String, note: String? = null, on: Boolean, glyph: Glyph? = null, onChange: (Boolean) -> Unit) = ListRow(
    title,
    Modifier.toggleable(on, role = Role.Switch, onValueChange = onChange),
    note,
    glyph,
) { NyxSwitch(on, onChange = null) }

/** For what cannot be taken back. */
@Composable
internal fun DangerButton(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) =
    NyxButton(text, onClick, modifier.fillMaxWidth(), ButtonLook.Danger)
