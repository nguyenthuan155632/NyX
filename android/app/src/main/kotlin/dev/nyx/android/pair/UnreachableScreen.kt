package dev.nyx.android.pair

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton

/** The code was fine, the Mac did not answer: most often Tailscale is off or the Mac sleeps. */
@Composable
fun NotAnsweringScreen(
    onBack: () -> Unit,
    onRetry: () -> Unit,
    onOpenTailscale: () -> Unit,
    onEnterAddress: () -> Unit,
) = MessagePage(
    onBack = onBack,
    headline = "Can’t reach your Mac",
    message = "The code is right, but the Mac isn’t answering.",
    picture = { DevicesPicture(Meeting.Apart) },
    actions = {
        NyxButton("Try again", onRetry, Modifier.fillMaxWidth())
        Spacer(Modifier.height(8.dp))
        NyxButton("Open Tailscale", onOpenTailscale, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        QuietButton("Enter the Mac’s address", onEnterAddress, Modifier.fillMaxWidth())
    },
) {
    NyxCard(Modifier.fillMaxWidth(), spacing = 14.dp) {
        Hint(
            Glyphs.Globe,
            "Check Tailscale",
            "It must be on, with the same account, on both the phone and the Mac.",
        )
        Divider()
        Hint(Glyphs.Laptop, "Wake the Mac", "NyX can’t answer while the Mac sleeps.")
    }
}

/** The Mac answered and turned the code down. A new code is the only way on. */
@Composable
fun CodeRefusedScreen(expired: Boolean, onTypeAgain: () -> Unit) = MessagePage(
    onBack = onTypeAgain,
    headline = if (expired) "That code has expired" else "That code didn’t match",
    message = if (expired) {
        "Codes last two minutes. Type the one your Mac shows now."
    } else {
        "Check the code in the Pair phone window on your Mac and type it again."
    },
    picture = { DevicesPicture(Meeting.Apart) },
    actions = { NyxButton("Try again", onTypeAgain, Modifier.fillMaxWidth()) },
)

@Composable
private fun Hint(glyph: Glyph, title: String, text: String) {
    Row(
        Modifier.semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        GlyphIcon(glyph, 22.dp, Nyx.colors.onTint)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = NyxType.rowTitle)
            Text(text, style = NyxType.rowText, color = Nyx.colors.muted)
        }
    }
}
