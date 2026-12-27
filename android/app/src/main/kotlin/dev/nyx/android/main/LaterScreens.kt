package dev.nyx.android.main

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

@Composable
fun ChangesScreen(bottom: Dp) = LaterScreen(
    Glyphs.Changes,
    "Changes",
    "Reading the changes of a tab comes with a later version. Until then they are in the Git panel on your Mac.",
    bottom,
)

@Composable
fun FindingsScreen(bottom: Dp) = LaterScreen(
    Glyphs.Findings,
    "Findings",
    "The findings of a code review come with a later version. Until then they are in the Git panel on your Mac.",
    bottom,
)

/** Says plainly that there is nothing here yet. */
@Composable
fun LaterScreen(glyph: Glyph, title: String?, text: String, bottom: Dp) {
    Box(Modifier.fillMaxSize().padding(bottom = bottom), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 480.dp).verticalScroll(rememberScrollState()).padding(28.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier.size(88.dp).background(Nyx.colors.sunken, RoundedCornerShape(28.dp)),
                contentAlignment = Alignment.Center,
            ) { GlyphIcon(glyph, 36.dp, Nyx.colors.muted) }
            if (title != null) {
                Text(
                    title,
                    Modifier.semantics { heading() },
                    style = NyxType.headline,
                    textAlign = TextAlign.Center,
                )
            }
            Text(text, style = NyxType.message, color = Nyx.colors.muted, textAlign = TextAlign.Center)
        }
    }
}
