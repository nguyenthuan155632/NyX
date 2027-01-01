package dev.nyx.android.agent.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.rememberCopy
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.diff.Stretch
import dev.nyx.android.diff.colour
import dev.nyx.android.diff.languageOf
import dev.nyx.android.diff.of
import kotlinx.coroutines.delay

/** Code in an answer: its language, a button to copy it, and its lines as they are, which scroll sideways. */
@Composable
internal fun CodeBox(code: String, language: String?, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val terminal = Nyx.terminal
    val copy = rememberCopy()
    var copied by remember { mutableStateOf(false) }
    if (copied) {
        LaunchedEffect(Unit) {
            delay(COPIED_MS)
            copied = false
        }
    }
    val plain = LocalPlainSymbols.current
    val shown = remember(code, language, terminal, plain) { Documents.code(code, language, terminal, plain) }
    // Its lines are cut where they scroll, so the corners need no clip.
    Column(modifier.fillMaxWidth().background(colors.sunken, FieldShape)) {
        Row(Modifier.padding(start = Space.s16, end = Space.s4), verticalAlignment = Alignment.CenterVertically) {
            Text(language ?: stringResource(R.string.agent_code), Modifier.weight(1f), style = NyxType.tag, color = colors.muted)
            RoundButton(
                if (copied) Glyphs.Yes else Glyphs.Copy,
                stringResource(if (copied) R.string.agent_copied else R.string.agent_copy_code),
                onClick = {
                    copy(code)
                    copied = true
                },
                icon = 18.dp,
                color = colors.muted,
            )
        }
        Text(
            shown,
            Modifier.horizontalScroll(rememberScrollState()).padding(start = Space.s16, end = Space.s16, bottom = Space.s16),
            style = AgentType.code,
            softWrap = false,
        )
    }
}

private const val COPIED_MS = 2_000L

/** The names that differ from the end of a file name. */
private val Endings = mapOf(
    "typescript" to "ts", "javascript" to "js", "kotlin" to "kt", "python" to "py", "rust" to "rs", "shell" to "sh", "console" to "sh",
)

internal fun coloured(code: String, name: String?, colors: TerminalColors): AnnotatedString {
    val known = name?.lowercase()?.let { languageOf("x." + (Endings[it] ?: it)) } ?: return AnnotatedString(code)
    return buildAnnotatedString {
        var open: Stretch? = null
        code.lines().forEachIndexed { index, line ->
            if (index > 0) append('\n')
            val start = length
            append(line)
            val found = known.colour(line, open)
            for (span in found.spans) addStyle(SpanStyle(colors.of(span.token)), start + span.start, start + span.end)
            open = found.open
        }
    }
}
