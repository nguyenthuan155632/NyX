package dev.nyx.android.agent.steps

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.TerminalColors

/** The most lines shown here. The terminal has the rest. */
private const val MOST_LINES = 120

/** What a command printed, or code, on the dark of the terminal. Long lines scroll sideways. */
@Composable
fun CodeBlock(text: String, modifier: Modifier = Modifier) {
    val (shown, hidden) = remember(text) { lastLines(text, MOST_LINES).let { colored(it.first) to it.second } }
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(TerminalColors.Dark.background)
            .padding(vertical = 10.dp),
    ) {
        if (hidden > 0) {
            Text(
                pluralStringResource(R.plurals.agent_lines_earlier, hidden, hidden),
                Modifier.padding(horizontal = 12.dp),
                style = NyxType.path,
                color = TerminalColors.Dark.brightBlack,
            )
        }
        Text(
            shown,
            Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
            style = NyxType.path,
            color = TerminalColors.Dark.foreground,
            softWrap = false,
        )
    }
}

private fun colored(text: String): AnnotatedString = buildAnnotatedString {
    for (run in parseAnsi(text)) {
        val color = run.colour?.let { TerminalColors.Dark.ansi[it] } ?: if (run.dim) TerminalColors.Dark.brightBlack else TerminalColors.Dark.foreground
        withStyle(SpanStyle(color, fontWeight = if (run.bold) FontWeight.SemiBold else null)) { append(run.text) }
    }
}
