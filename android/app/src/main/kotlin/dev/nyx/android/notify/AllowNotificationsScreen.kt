package dev.nyx.android.notify

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton

private val Bell = Glyph(24f, 1.7f) { line("M6 16.5 V11 a6 6 0 0 1 12 0 v5.5 l1.5 1.5 h-15 z M10 20.5 h4") }

/** Says what the notifications are for, before Android asks. */
@Composable
fun AllowNotificationsScreen(onAllow: () -> Unit, onNotNow: () -> Unit) = Box(
    Modifier
        .fillMaxSize()
        .background(Nyx.colors.background)
        .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout)),
    contentAlignment = Alignment.Center,
) {
    val colors = Nyx.colors
    Column(
        Modifier
            .widthIn(max = 480.dp)
            .verticalScroll(rememberScrollState())
            .padding(start = 32.dp, end = 32.dp, top = 24.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.padding(bottom = 6.dp).size(76.dp).background(colors.tint, RoundedCornerShape(28.dp)),
            contentAlignment = Alignment.Center,
        ) { GlyphIcon(Bell, 34.dp, colors.onTint) }
        Text(
            "Hear when an agent needs you",
            Modifier.padding(horizontal = 40.dp).semantics { heading() },
            style = NyxType.title.copy(fontSize = 28.sp, lineHeight = 32.sp),
            textAlign = TextAlign.Center,
        )
        Text(
            "NyX sends two kinds: an agent needs an answer, or it finished.",
            style = NyxType.note.copy(lineHeight = 24.sp),
            color = colors.muted,
            textAlign = TextAlign.Center,
        )
        Column(
            Modifier.fillMaxWidth().padding(top = 10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            NyxButton("Allow notifications", onAllow, Modifier.fillMaxWidth())
            QuietButton("Not now", onNotNow, Modifier.fillMaxWidth())
        }
    }
}
