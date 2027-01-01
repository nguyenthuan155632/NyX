package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.home.tabs.TabMenu
import dev.nyx.android.link.Window
import dev.nyx.android.words.headline
import dev.nyx.android.words.rememberWords
import dev.nyx.android.words.tabsIn

/** While the Mac is away its last state is shown, but faded. */
internal fun Modifier.fadedUnless(online: Boolean): Modifier = alpha(if (online) 1f else 0.6f)

/** [modifier] is for every card, where the list around them is not faded as a whole. */
internal fun LazyListScope.waitingCards(home: HomeView, modifier: Modifier = Modifier) {
    itemsIndexed(home.waiting, key = { _, it -> "waiting ${it.pane.id}" }, contentType = { _, _ -> "waiting" }) { place, it ->
        WaitingCard(
            waiting = it,
            now = home.now,
            online = home.online,
            onAnswer = { home.actions.open(it.window, it.tab, it.pane.id) },
            onSeeTerminal = { home.onTerminal(it.window, it.tab.id, it.pane.id) },
            modifier = modifier,
            answers = home.actions.answers?.invoke(it.pane.id),
            place = place,
        )
    }
}

/** The windows with their tabs, in [columns]. */
internal fun LazyListScope.windows(home: HomeView, columns: Int = 1, modifier: Modifier = Modifier) {
    for (window in home.workspace?.windows.orEmpty()) {
        item(key = "window ${window.id}", contentType = "window") {
            WindowHeader(window, home, modifier)
        }
        items(window.tabs.chunked(columns), key = { "tab ${it.first().id}" }, contentType = { "tab" }) { row ->
            Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                for (tab in row) {
                    // A tab before it can go: what is open at this one must not stay behind for the next.
                    key(tab.id) {
                        TabCard(
                            tab,
                            home.now,
                            onOpen = { home.onOpen(window.id, tab, it) },
                            Modifier.weight(1f),
                            menu = home.actions.tabMenu?.let { { TabMenu(window.id, tab, it, enabled = home.online) } },
                        )
                    }
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** What matters now, in one sentence. Not while the Mac is away: nobody knows then. */
@Composable
internal fun HomeHeadline(home: HomeView, modifier: Modifier = Modifier, style: TextStyle = NyxType.headline) {
    val workspace = home.workspace ?: return
    val headline = headline(workspace, rememberWords())
    Column(
        modifier.padding(bottom = if (headline.note == null) 0.dp else 2.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(headline.title, Modifier.semantics { heading() }, style = style)
        headline.note?.let { Text(it, style = NyxType.note, color = Nyx.colors.muted) }
    }
}

@Composable
private fun WindowHeader(window: Window, home: HomeView, modifier: Modifier) {
    val colors = Nyx.colors
    Row(
        modifier.fillMaxWidth().padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // With large letters there is no room for both beside the button.
        FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.home_window, window.number),
                Modifier.semantics { heading() },
                style = NyxType.label,
                color = colors.muted,
            )
            Text(tabsIn(window, rememberWords()), style = NyxType.small, color = colors.muted)
        }
        QuietButton(
            home.actions.newLabel,
            { home.actions.openNew(window.id) },
            Modifier.layoutTrim(top = 4.dp, bottom = 8.dp),
            enabled = home.online,
            glyph = Glyphs.Plus,
            // The whole list is faded then.
            disabledColor = colors.onTint,
        )
    }
}
