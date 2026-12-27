package dev.nyx.android.main

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.link.Pane
import kotlinx.coroutines.launch

/** For what the NyX on the Mac cannot send yet. */
@Composable
fun NotYet(glyph: Glyph, @StringRes text: Int, bottom: Dp, modifier: Modifier = Modifier) =
    EmptyState(glyph, stringResource(R.string.main_not_yet), stringResource(text), modifier, bottom = bottom)

/** Beside the tabs, in the place of a terminal. */
@Composable
fun NoTerminalYet(bottom: Dp) = NotYet(Glyphs.Workspace, R.string.main_terminal_not_yet, bottom)

/** The same with the screen for itself. */
@Composable
fun NoTerminalYet(pane: Pane?, bottom: Dp, onBack: () -> Unit) = Column(Modifier.fillMaxSize()) {
    BackBar(onBack) {
        Text(pane?.name.orEmpty(), style = NyxType.rowTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    Box(Modifier.weight(1f)) { NoTerminalYet(bottom) }
}

/**
 * An agent of a Mac that does not send its conversation: what it asks is known all the same, and can be answered
 * with a line of text. [pane] is null once it is closed.
 */
@Composable
fun PlainAgentScreen(pane: Pane?, online: Boolean, bottom: Dp, onBack: () -> Unit, onAnswer: suspend (String) -> Result<Unit>) =
    Column(Modifier.fillMaxSize().imePadding()) {
        BackBar(onBack) {
            Text(pane?.name.orEmpty(), style = NyxType.rowTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        val asks = pane?.state == Pane.State.Waiting
        Box(Modifier.weight(1f)) {
            NotYet(Glyphs.Workspace, R.string.main_agent_not_yet, if (asks) 0.dp else bottom)
        }
        if (pane == null || !asks) return@Column
        var text by rememberSaveable(pane.id, pane.question) { mutableStateOf("") }
        var sending by remember(pane.id, pane.question) { mutableStateOf(false) }
        var refused by remember(pane.id, pane.question) { mutableStateOf<String?>(null) }
        val scope = rememberCoroutineScope()
        Column(
            Modifier
                .align(Alignment.CenterHorizontally)
                .widthIn(max = 560.dp)
                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp + bottom),
        ) {
            pane.question?.let { question ->
                NyxCard(Modifier.fillMaxWidth().padding(bottom = 12.dp)) { Text(question, style = NyxType.body) }
            }
            val labels = ReplyLabels(
                stringResource(R.string.main_answer_field),
                speak = "",
                send = stringResource(R.string.main_answer_send),
            )
            ReplyField(
                text,
                { text = it },
                stringResource(R.string.main_answer_field),
                labels,
                onSend = {
                    if (sending) return@ReplyField
                    sending = true
                    scope.launch {
                        // What did not arrive stays in the field.
                        onAnswer(text.trim()).fold({ text = ""; refused = null }, { refused = it.message })
                        sending = false
                    }
                },
                enabled = online && !sending,
            )
            refused?.let { why ->
                Text(
                    why,
                    Modifier.padding(horizontal = 4.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                    style = NyxType.small,
                    color = Nyx.colors.bad,
                )
            }
        }
    }
