package dev.nyx.android.terminal

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.main.LaterScreen

/** Holds the place of the terminal. The route that leads here already names the window, the tab and the pane. */
@Composable
fun TerminalScreen(title: String, bottom: Dp, onBack: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        BackBar(onBack) {
            Text(title, style = NyxType.cardTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.weight(1f)) {
            LaterScreen(Glyphs.Workspace, null, "The terminal arrives in the next version.", bottom)
        }
    }
}
