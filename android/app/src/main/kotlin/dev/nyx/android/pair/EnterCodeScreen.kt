package dev.nyx.android.pair

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.debug.debugMenuGesture
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton

/** The Mac turned the last code down, wrong or expired. [triesLeft] is null when the Mac did not say. */
data class Refusal(
    val triesLeft: Int?,
    /** The Mac takes no code at all for some minutes. */
    val blocked: Boolean = false,
)

/** Where the Mac is and the code it shows, the first time and again after a [refusal]. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun EnterCodeScreen(
    address: String,
    onAddress: (String) -> Unit,
    entry: CodeEntry,
    onEntry: (CodeEntry) -> Unit,
    onPair: () -> Unit,
    onScan: () -> Unit,
    onPaste: () -> Unit,
    refusal: Refusal? = null,
) {
    var atAddress by remember { mutableStateOf(false) }
    FormPage(
        // Above the keyboard the line below the code just fits without this.
        top = { Spacer(Modifier.height(if (WindowInsets.isImeVisible) 4.dp else 40.dp)) },
        intro = {
            if (refusal == null) {
                CodeIntro(stringResource(R.string.pair_welcome), stringResource(R.string.pair_welcome_text))
            } else if (refusal.blocked) {
                CodeIntro(stringResource(R.string.pair_blocked), stringResource(R.string.pair_blocked_text))
            } else {
                CodeIntro(stringResource(R.string.pair_refused), stringResource(R.string.pair_refused_text))
            }
        },
        actions = {
            // The keyboard leaves little room, and whoever types has chosen not to scan.
            if (!WindowInsets.isImeVisible) {
                NyxButton(
                    stringResource(R.string.pair_scan_instead),
                    onScan,
                    Modifier.fillMaxWidth(),
                    ButtonLook.Tinted,
                    glyph = Glyphs.Scan,
                )
            }
            NyxButton(stringResource(R.string.pair), onPair, Modifier.fillMaxWidth(), enabled = entry.isComplete && address.isNotBlank())
        },
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.pair_address_label),
                Modifier.weight(1f).clearAndSetSemantics {},
                style = NyxType.label,
                color = Nyx.colors.muted,
            )
            QuietButton(stringResource(R.string.pair_paste_link), onPaste)
        }
        NyxField(
            value = address,
            onChange = onAddress,
            label = stringResource(R.string.pair_address_label),
            placeholder = stringResource(R.string.pair_address_example),
            modifier = Modifier.onFocusChanged { atAddress = it.hasFocus },
            style = NyxType.path.copy(fontSize = NyxType.message.fontSize, lineHeight = NyxType.message.lineHeight),
            options = KeyboardOptions(
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Next,
            ),
        )
        Spacer(Modifier.height(20.dp))
        CodeBoxes(entry, onEntry, onDone = { if (address.isNotBlank()) onPair() }, alone = address.isNotBlank() && !atAddress)
        Spacer(Modifier.height(14.dp))
        if (refusal == null) {
            Text(stringResource(R.string.pair_code_changes), style = NyxType.small, color = Nyx.colors.muted)
        } else {
            RefusalLine(refusal)
        }
        Spacer(Modifier.height(16.dp))
    }
}

/** The Mac was found and looks at [code]. It is empty after a scan, and then there is nothing to show of it. */
@Composable
fun CheckingScreen(code: String) = FormPage(
    top = { Spacer(Modifier.height(40.dp)) },
    intro = { CodeIntro(stringResource(R.string.pair_checking), stringResource(R.string.pair_checking_text)) },
    actions = {},
) {
    if (code.isNotEmpty()) SentCode(code)
    Row(
        Modifier.fillMaxWidth().padding(top = 20.dp).heightIn(min = 41.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.Working, 20.dp, Nyx.colors.muted)
        Text(stringResource(R.string.pair_asking), style = NyxType.status, color = Nyx.colors.muted)
    }
}

@Composable
private fun ColumnScope.CodeIntro(title: String, text: String) {
    Logo(56.dp, Modifier.debugMenuGesture())
    Spacer(Modifier.height(20.dp))
    Text(title, Modifier.semantics { heading() }, style = NyxType.welcome)
    Spacer(Modifier.height(20.dp))
    Text(text, style = NyxType.lead, color = Nyx.colors.muted)
    Spacer(Modifier.height(32.dp))
}

@Composable
private fun RefusalLine(refusal: Refusal) = Row(
    Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val left = refusal.triesLeft
    GlyphIcon(Glyphs.CrossSmall, 18.dp, Nyx.colors.bad)
    Text(
        if (refusal.blocked) {
            stringResource(R.string.pair_blocked_why)
        } else if (left == null) {
            stringResource(R.string.pair_refused_why)
        } else {
            pluralStringResource(R.plurals.pair_refused_tries, left, left)
        },
        style = NyxType.statusStrong,
        color = Nyx.colors.bad,
    )
}
