package dev.nyx.android.home.wide

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.council.councilCards
import dev.nyx.android.design.NyxType
import dev.nyx.android.home.HomeHeadline
import dev.nyx.android.home.HomeView
import dev.nyx.android.home.MacStatus
import dev.nyx.android.home.OfflineBanner
import dev.nyx.android.home.UsageButton
import dev.nyx.android.home.fadedUnless
import dev.nyx.android.home.skeletons
import dev.nyx.android.home.waitingCards
import dev.nyx.android.home.windows
import dev.nyx.android.look.lookCard

/** Of what the rail leaves: 364 dp of the 808 in the design. */
private const val LEFT = 364f / 808f

/** A phone on its side: what needs the user at the left, the tabs at the right. Each side scrolls by itself. */
@Composable
internal fun LowHome(home: HomeView) = Row(Modifier.fillMaxSize()) {
    val end = 16.dp + home.bottom
    LazyColumn(
        Modifier.weight(LEFT),
        contentPadding = PaddingValues(start = 4.dp, end = 16.dp, top = 16.dp, bottom = end),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (home.away) item(key = "offline") { OfflineBanner(home) }
        when {
            home.workspace == null -> item(key = "headline") {
                Text(
                    stringResource(R.string.home_loading),
                    Modifier.semantics { heading() },
                    style = NyxType.headlineLow,
                )
            }
            home.online -> item(key = "headline") { HomeHeadline(home, style = NyxType.headlineLow) }
        }
        waitingCards(home, Modifier.fadedUnless(home.online))
        if (home.workspace != null) councilCards(home.councils, Modifier.fadedUnless(home.online))
        if (home.workspace != null) lookCard(home.look, home.now, home.online, Modifier.fadedUnless(home.online))
        item(key = "mac") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                UsageButton(home.actions.openUsage)
                MacStatus(home.macName, home.online, home.actions.openSettings, connecting = home.connecting)
            }
        }
    }
    LazyColumn(
        Modifier.weight(1 - LEFT).fadedUnless(home.online),
        contentPadding = PaddingValues(start = 8.dp, end = 16.dp, top = 10.dp, bottom = end),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (home.workspace == null) skeletons() else windows(home)
    }
}
