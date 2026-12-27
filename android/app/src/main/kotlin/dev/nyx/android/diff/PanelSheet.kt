package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import kotlinx.coroutines.launch

/** The sheet of these designs, on the ground of a card. [content] gets a function that slides it away first. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PanelSheet(
    title: String,
    onDismiss: () -> Unit,
    handle: Boolean = true,
    content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit,
) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        sheetMaxWidth = 560.dp,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        containerColor = Nyx.colors.card,
        contentColor = Nyx.colors.ink,
        scrimColor = Nyx.colors.scrim,
        dragHandle = if (handle) ({ Handle() }) else null,
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, top = if (handle) 18.dp else 24.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(title, Modifier.semantics { heading() }, style = DiffType.sheetTitle)
            content { then ->
                scope.launch { sheet.hide() }.invokeOnCompletion {
                    onDismiss()
                    then()
                }
            }
        }
    }
}

@Composable
private fun Handle() {
    Box(
        Modifier
            .padding(top = 12.dp)
            .size(36.dp, 4.dp)
            .background(Nyx.colors.muted.copy(alpha = 0.5f), CircleShape),
    )
}

/** One of several to choose from, with a word about it. */
@Composable
fun OptionRow(title: String, note: String, selected: Boolean, onSelect: () -> Unit) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(18.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 82.dp)
            .clip(shape)
            .border(if (selected) 2.dp else 1.dp, if (selected) colors.accent else colors.line, shape)
            .selectable(selected, role = Role.RadioButton, onClick = onSelect)
            .padding(start = 22.dp, end = 16.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(17.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(22.dp)
                .border(if (selected) 2.dp else 1.5.dp, if (selected) colors.accent else colors.muted, CircleShape),
            contentAlignment = Alignment.Center,
        ) { if (selected) Box(Modifier.size(12.dp).background(colors.accent, CircleShape)) }
        Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Text(title, style = DiffType.groupTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(note, style = NyxType.small, color = colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}
