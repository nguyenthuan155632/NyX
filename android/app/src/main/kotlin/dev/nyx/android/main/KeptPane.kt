package dev.nyx.android.main

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.Pane

/** In the place of a pane that the person keeps on the Mac. */
@Composable
fun KeptPane(bottom: Dp) =
    EmptyState(Glyphs.Laptop, stringResource(R.string.kept_title), stringResource(R.string.kept_text), bottom = bottom)

/** The same with the screen for itself. */
@Composable
fun KeptPane(pane: Pane, bottom: Dp, onBack: () -> Unit) = Column(Modifier.fillMaxSize()) {
    BackBar(onBack) { Text(pane.name, style = NyxType.rowTitle, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    Box(Modifier.weight(1f)) { KeptPane(bottom) }
}
