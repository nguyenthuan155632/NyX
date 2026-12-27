package dev.nyx.android.terminal

import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import java.util.Date

/** Bars where the first lines will be. */
@Composable
fun OpeningPage(palette: TermPalette) {
    Column(
        Modifier
            .fillMaxSize()
            .background(palette.background)
            .semantics { contentDescription = "Opening the terminal" }
            .padding(horizontal = 14.dp, vertical = 18.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        for (share in listOf(48, 30, 72, 66, 70, 40, 52, 34, 58, 44, 62, 26)) {
            Box(
                Modifier
                    .fillMaxWidth(share / 100f)
                    .height(11.dp)
                    .background(palette.placeholder, RoundedCornerShape(5.dp)),
            )
        }
    }
}

/** In place of a terminal that is not there. A null action has no button. */
@Composable
fun NoTerminalPage(
    palette: TermPalette,
    title: String,
    text: String,
    onOtherPane: (() -> Unit)?,
    onNewTab: (() -> Unit)?,
) {
    Box(Modifier.fillMaxSize().background(palette.background), contentAlignment = Alignment.Center) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 32.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            GlyphIcon(Glyphs.Prompt, 36.dp, palette.faint)
            Text(
                title,
                Modifier.semantics { heading() },
                style = NyxType.question.copy(fontSize = 27.sp, lineHeight = 31.sp),
                color = palette.text,
                textAlign = TextAlign.Center,
            )
            Text(
                text,
                style = NyxType.note.copy(lineHeight = 24.sp),
                color = palette.quiet,
                textAlign = TextAlign.Center,
            )
            if (onOtherPane != null) NyxButton("Go to another pane", onOtherPane, look = ButtonLook.Tinted)
            if (onNewTab != null) TerminalButton("New tab", palette, onNewTab)
        }
    }
}

/** Below the last output of a shell that did not start. */
@Composable
fun FailedPanel(onClosePane: () -> Unit, onNewTab: () -> Unit) {
    Column(Modifier.background(Nyx.colors.card)) {
        Divider()
        Column(
            Modifier.padding(horizontal = 20.dp, vertical = 18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("The shell didn’t start", Modifier.semantics { heading() }, style = NyxType.question)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                NyxButton("Close pane", onClosePane, Modifier.weight(1f), ButtonLook.Outlined)
                NyxButton("New tab", onNewTab, Modifier.weight(1f))
            }
        }
    }
}

@Composable
fun OfflineBanner(since: Long?, onRetry: () -> Unit) {
    val context = LocalContext.current
    val time = since?.let { DateFormat.getTimeFormat(context).format(Date(it * 1000)) }
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 10.dp)
            .fillMaxWidth()
            .background(Nyx.colors.badSoft, RoundedCornerShape(16.dp))
            .padding(start = 14.dp, end = 6.dp, top = 6.dp, bottom = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.Offline, 21.dp, Nyx.colors.bad)
        Text(
            if (time == null) "Mac offline. This is how it was last." else "Mac offline. This is how it was at $time.",
            Modifier.weight(1f),
            style = TerminalType.banner,
        )
        QuietButton("Retry", onRetry, Modifier.padding(horizontal = 6.dp), color = Nyx.colors.bad)
    }
}

@Composable
fun ReadOnlyNote() {
    Column(Modifier.background(Nyx.colors.card)) {
        Divider()
        Text(
            "You can read and copy. Typing comes back with the Mac.",
            Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp),
            style = TerminalType.note,
            color = Nyx.colors.muted,
        )
    }
}
