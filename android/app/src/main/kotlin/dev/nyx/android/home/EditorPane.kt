package dev.nyx.android.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.isEditor
import dev.nyx.android.link.pane

/** In the place of a pane in which an editor runs on the Mac. */
@Composable
internal fun EditorPane(bottom: Dp) =
    EmptyState(Glyphs.Laptop, stringResource(R.string.terminal_is_editor), stringResource(R.string.terminal_on_mac), bottom = bottom)

/** The [page] about [pane], which makes room while an editor runs in that, and is as it was once the editor ends. */
@Composable
fun UnlessEditor(workspace: Workspace?, pane: Long, bottom: Dp, onBack: () -> Unit, page: @Composable () -> Unit) {
    val kept = rememberSaveableStateHolder()
    val now = workspace.pane(pane)?.name
    // The Mac calls it by the file then.
    var name by rememberSaveable(pane) { mutableStateOf("") }
    LaunchedEffect(now) { if (now != null) name = now }
    if (!workspace.isEditor(pane)) return kept.SaveableStateProvider("page") { page() }
    Column(Modifier.fillMaxSize()) {
        BackBar(onBack) { Text(name, style = NyxType.rowTitle, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        Box(Modifier.weight(1f)) { EditorPane(bottom) }
    }
}
