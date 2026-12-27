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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.debug.debugMenuGesture
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType

/** The Mac turned the last code down, wrong or expired. [triesLeft] is null when the Mac did not say. */
data class Refusal(val triesLeft: Int?)

/** Where the code is typed, the first time and again after a [refusal]. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun EnterCodeScreen(
    entry: CodeEntry,
    onEntry: (CodeEntry) -> Unit,
    onPair: () -> Unit,
    onScan: () -> Unit,
    refusal: Refusal? = null,
) = FormPage(
    top = { Spacer(Modifier.height(40.dp)) },
    intro = {
        if (refusal == null) {
            CodeIntro(stringResource(R.string.pair_welcome), stringResource(R.string.pair_welcome_text))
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
        NyxButton(stringResource(R.string.pair), onPair, Modifier.fillMaxWidth(), enabled = entry.isComplete)
    },
) {
    CodeBoxes(entry, onEntry, onDone = onPair)
    Spacer(Modifier.height(14.dp))
    if (refusal == null) {
        Text(stringResource(R.string.pair_code_changes), style = NyxType.small, color = Nyx.colors.muted)
    } else {
        RefusalLine(refusal)
    }
    Spacer(Modifier.height(16.dp))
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
        if (left == null) {
            stringResource(R.string.pair_refused_why)
        } else {
            pluralStringResource(R.plurals.pair_refused_tries, left, left)
        },
        style = NyxType.statusStrong,
        color = Nyx.colors.bad,
    )
}
