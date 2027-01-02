package dev.nyx.android.council

import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.seatBar
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilView
import dev.nyx.android.words.rememberWords
import java.util.Date

/** What one of them said, beside a bar in its colour. */
@Composable
internal fun TurnRow(council: CouncilView, turn: CouncilTurn, actions: PointActions) {
    val words = rememberWords()
    val color = if (turn.from == CouncilTurn.PERSON) Nyx.colors.ink else council.colorOf(turn.from)
    Column(Modifier.fillMaxWidth().seatBar(color), Arrangement.spacedBy(3.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val kind = turnKind(turn.kind, words)
            val who = turn.speaker(words)
            Text(if (kind == null) who else words.text(R.string.council_turn_by, who, kind), Modifier.weight(1f), style = NyxType.label, color = color)
            Text(clockTime(turn.at), style = NyxType.small, color = Nyx.colors.muted)
        }
        Text(turn.text, style = NyxType.message)
        if (turn.guided) Text(stringResource(R.string.council_guided), style = NyxType.small, color = Nyx.colors.muted)
        Cited(turn.cites, actions.openEvidence)
    }
}

/** The evidence among [cites], each with a way to it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Cited(cites: List<String>, open: (String) -> Unit) {
    val evidence = cites.filter { it.isEvidence() }
    if (evidence.isEmpty()) return
    FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        evidence.forEach { QuietButton(stringResource(R.string.council_evidence_named, it), { open(it) }, glyph = Glyphs.File) }
    }
}

internal fun String.isEvidence() = length > 1 && first() == 'e' && drop(1).all(Char::isDigit)

/** As the phone writes the time. [at] is in milliseconds. */
@Composable
internal fun clockTime(at: Long): String {
    val context = LocalContext.current
    return remember(at, context) { DateFormat.getTimeFormat(context).format(Date(at)) }
}
