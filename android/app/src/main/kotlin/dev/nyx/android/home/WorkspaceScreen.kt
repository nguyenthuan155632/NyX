package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.design.RailWidth
import dev.nyx.android.design.WideFrom
import dev.nyx.android.link.Window
import dev.nyx.android.link.Workspace
import dev.nyx.android.words.Headline
import dev.nyx.android.words.WaitingPane
import dev.nyx.android.words.headline
import dev.nyx.android.words.tabCount
import dev.nyx.android.words.waitingPanes

/** What can be done on the workspace screen. */
class HomeActions(
    val openTerminal: (window: Long, tab: Long, pane: Long) -> Unit,
    val answer: (pane: Long, text: String) -> Unit,
    val newTab: (window: Long) -> Unit,
    val retry: () -> Unit,
    val openSettings: () -> Unit,
)

/** The whole workspace of the Mac. [workspace] is null until the first snapshot; [now] is in Unix seconds. */
@Composable
fun WorkspaceScreen(
    macName: String,
    online: Boolean,
    workspace: Workspace?,
    now: Long,
    bottom: Dp,
    actions: HomeActions,
) {
    var answering by rememberSaveable { mutableStateOf<Long?>(null) }
    val waiting = workspace?.waitingPanes().orEmpty()

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val columns = if (maxWidth >= WideFrom - RailWidth) 2 else 1
        Column {
            HomeHeader(macName, online, actions.openSettings)
            if (!online) ReconnectingBanner(macName, actions.retry)
            LazyColumn(
                Modifier.fillMaxSize().alpha(if (online) 1f else 0.7f),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 16.dp + bottom),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val headline = workspace?.let(::headline) ?: Headline("One moment", "Fetching the tabs from $macName.")
                item(key = "headline") { Headline(headline) }
                items(waiting, key = { "waiting ${it.pane.id}" }) {
                    WaitingCard(
                        waiting = it,
                        now = now,
                        online = online,
                        onAnswer = { answering = it.pane.id },
                        onSeeTerminal = { actions.openTerminal(it.window, it.tab.id, it.pane.id) },
                    )
                }
                for (window in workspace?.windows.orEmpty()) window(window, columns, online, now, actions)
            }
        }
    }

    // Closes by itself when the agent no longer waits, for example after an answer on the Mac.
    waiting.find { it.pane.id == answering }?.let { asked: WaitingPane ->
        AnswerSheet(asked, onSend = { actions.answer(asked.pane.id, it) }, onDismiss = { answering = null })
    }
}

@Composable
private fun Headline(headline: Headline) {
    Column(
        Modifier.padding(start = 4.dp, end = 4.dp, top = 2.dp, bottom = if (headline.note == null) 2.dp else 4.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(headline.title, Modifier.semantics { heading() }, style = NyxType.headline)
        headline.note?.let { Text(it, style = NyxType.note, color = Nyx.colors.muted) }
    }
}

private fun LazyListScope.window(window: Window, columns: Int, online: Boolean, now: Long, actions: HomeActions) {
    item(key = "window ${window.id}") {
        WindowHeader(window, online, onNewTab = { actions.newTab(window.id) })
    }
    items(window.tabs.chunked(columns), key = { "tab ${it.first().id}" }) { row ->
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            for (tab in row) {
                TabCard(tab, now, onOpen = { actions.openTerminal(window.id, tab.id, it) }, Modifier.weight(1f))
            }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

@Composable
private fun WindowHeader(window: Window, online: Boolean, onNewTab: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "Window ${window.number}",
            Modifier.semantics { heading() },
            style = NyxType.label,
            color = colors.muted,
        )
        Text(tabCount(window.tabs.size), Modifier.weight(1f), style = NyxType.small, color = colors.muted)
        QuietButton(
            "New tab",
            onNewTab,
            Modifier.layoutTrim(top = 4.dp, bottom = 8.dp),
            enabled = online,
            glyph = Glyphs.Plus,
        )
    }
}
