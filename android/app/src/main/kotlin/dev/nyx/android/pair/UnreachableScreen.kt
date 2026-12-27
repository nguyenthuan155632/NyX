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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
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
    headline = stringResource(R.string.pair_unreachable),
    message = stringResource(R.string.pair_unreachable_text),
    picture = { DevicesPicture(Meeting.Apart) },
    actions = {
        NyxButton(stringResource(R.string.try_again), onRetry, Modifier.fillMaxWidth())
        Spacer(Modifier.height(8.dp))
        NyxButton(
            stringResource(R.string.pair_open_tailscale),
            onOpenTailscale,
            Modifier.fillMaxWidth(),
            ButtonLook.Outlined,
        )
        QuietButton(stringResource(R.string.pair_enter_address), onEnterAddress, Modifier.fillMaxWidth())
    },
) {
    NyxCard(Modifier.fillMaxWidth(), spacing = 14.dp) {
        Hint(
            Glyphs.Globe,
            stringResource(R.string.pair_check_tailscale),
            stringResource(R.string.pair_check_tailscale_text),
        )
        Divider()
        Hint(
            Glyphs.Laptop,
            stringResource(R.string.pair_wake_mac),
            stringResource(R.string.pair_wake_mac_text),
        )
    }
}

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
