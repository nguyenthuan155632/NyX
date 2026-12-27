package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

internal object SettingsType {
    val pageTitle = NyxType.question.copy(fontSize = 22.sp, lineHeight = 26.sp)
    val row = NyxType.note.copy(lineHeight = 22.sp, fontWeight = FontWeight.Medium)
    val rowNote = NyxType.small.copy(lineHeight = 19.sp)
    val hint = NyxType.rowText.copy(lineHeight = 21.sp)
}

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
internal fun PageBar(title: String, onBack: () -> Unit) = BackBar(onBack, Modifier.padding(vertical = 2.dp)) {
    Text(
        title,
        Modifier.padding(start = 4.dp).semantics { heading() },
        style = SettingsType.pageTitle,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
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
    if (title != null) GroupTitle(title)
    val colors = Nyx.colors
    Column(
        modifier
            .fillMaxWidth()
            .clip(CardShape)
            .background(colors.card)
            .border(1.dp, colors.line, CardShape)
            .padding(vertical = 5.dp),
        content = content,
    )
}

@Composable
internal fun GroupTitle(title: String) = Text(
    title,
    Modifier.padding(4.dp).semantics { heading() },
    style = NyxType.label,
    color = Nyx.colors.muted,
)

/** The line between two rows. [indented] leaves the column of the icons open. */
@Composable
internal fun RowLine(indented: Boolean = false) =
    Divider(Modifier.padding(start = if (indented) 53.dp else 17.dp, end = 17.dp))

@Composable
internal fun SettingsRow(
    title: String,
    note: String? = null,
    modifier: Modifier = Modifier,
    glyph: Glyph? = null,
    onClick: (() -> Unit)? = null,
    end: @Composable () -> Unit = {
        if (onClick != null) GlyphIcon(SettingsGlyphs.Chevron, 17.dp, Nyx.colors.muted)
    },
) = Row(
    modifier
        .fillMaxWidth()
        .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
        .heightIn(min = 60.dp)
        .padding(horizontal = 17.dp, vertical = 4.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    if (glyph != null) GlyphIcon(glyph, 22.dp, Nyx.colors.muted)
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
        Text(title, style = SettingsType.row)
        if (note != null) Text(note, style = SettingsType.rowNote, color = Nyx.colors.muted)
    }
    end()
}

/** One of several, with a tick on the [chosen] one. Put them in a `selectableGroup`. */
@Composable
internal fun ChoiceRow(title: String, note: String? = null, chosen: Boolean, onChoose: () -> Unit) = SettingsRow(
    title,
    note,
    Modifier.selectable(chosen, role = Role.RadioButton, onClick = onChoose),
) {
    Box(Modifier.size(22.dp)) {
        if (chosen) GlyphIcon(SettingsGlyphs.Chosen, 22.dp, Nyx.colors.onTint)
    }
}

/** The whole row turns the switch. */
@Composable
internal fun SwitchRow(title: String, note: String? = null, on: Boolean, onChange: (Boolean) -> Unit) = SettingsRow(
    title,
    note,
    Modifier.toggleable(on, role = Role.Switch, onValueChange = onChange),
) { SwitchPicture(on) }

@Composable
private fun SwitchPicture(on: Boolean) {
    val colors = Nyx.colors
    Box(
        Modifier
            .size(52.dp, 32.dp)
            .background(if (on) colors.accent else colors.sunken, RoundedCornerShape(16.dp))
            .border(2.dp, if (on) Color.Transparent else colors.muted, RoundedCornerShape(16.dp)),
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            Modifier
                .offset(x = if (on) 24.dp else 8.dp)
                .size(if (on) 24.dp else 16.dp)
                .background(if (on) colors.onAccent else colors.muted, CircleShape),
        )
    }
}

/** For what cannot be taken back. */
@Composable
internal fun DangerButton(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val colors = Nyx.colors
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(RoundedCornerShape(26.dp))
            .background(if (colors.isDark) Color(0xFF472824) else Color(0xFFF6DEDA))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, style = NyxType.button, color = colors.bad) }
}
