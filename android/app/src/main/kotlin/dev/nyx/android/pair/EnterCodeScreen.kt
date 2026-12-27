package dev.nyx.android.pair

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.debug.debugMenuGesture
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun EnterCodeScreen(
    entry: CodeEntry,
    onEntry: (CodeEntry) -> Unit,
    onPair: () -> Unit,
    onScan: () -> Unit,
) = FormPage(
    top = { Spacer(Modifier.height(40.dp)) },
    intro = {
        Logo(56.dp, Modifier.debugMenuGesture())
        Spacer(Modifier.height(20.dp))
        Text("Your Mac’s terminal, in your hand", Modifier.semantics { heading() }, style = NyxType.welcome)
        Spacer(Modifier.height(20.dp))
        Text(
            "Open NyX on your Mac and choose Pair phone. Then type the code it shows.",
            style = NyxType.lead,
            color = Nyx.colors.muted,
        )
        Spacer(Modifier.height(32.dp))
    },
    actions = {
        // The keyboard leaves little room, and whoever types has chosen not to scan.
        if (!WindowInsets.isImeVisible) {
            NyxButton(
                "Scan the code instead",
                onScan,
                Modifier.fillMaxWidth(),
                ButtonLook.Tinted,
                glyph = Glyphs.Scan,
            )
        }
        NyxButton("Pair", onPair, Modifier.fillMaxWidth(), enabled = entry.isComplete)
    },
) {
    CodeBoxes(entry, onEntry, onDone = onPair)
    Spacer(Modifier.height(14.dp))
    Text("The code changes every two minutes.", style = NyxType.small, color = Nyx.colors.muted)
    Spacer(Modifier.height(16.dp))
}
