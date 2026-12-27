package dev.nyx.android.pair

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

internal val PaperWidth = 480.dp

/**
 * The paper every pairing screen is written on, at most [widest] wide. It keeps clear of the system bars but for
 * the one at the bottom, which each page leaves room for itself: a page that scrolls runs on under it.
 */
@Composable
fun PairPaper(widest: Dp = PaperWidth, content: @Composable (height: Dp) -> Unit) {
    Box(
        Modifier
            .fillMaxSize()
            .background(Nyx.colors.background)
            .windowInsetsPadding(
                WindowInsets.systemBars.union(WindowInsets.displayCutout)
                    .only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
            ),
        contentAlignment = Alignment.TopCenter,
    ) {
        BoxWithConstraints(Modifier.widthIn(max = widest).fillMaxSize()) { content(maxHeight) }
    }
}

/**
 * A picture, a headline and a message in the middle, the actions at the bottom. On a low screen the whole page
 * scrolls instead of squeezing the message between them.
 */
@Composable
fun MessagePage(
    onBack: () -> Unit,
    headline: String,
    message: String,
    picture: @Composable () -> Unit,
    actions: @Composable ColumnScope.() -> Unit,
    more: @Composable ColumnScope.() -> Unit = {},
) = PairPaper { height ->
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = height).navigationBarsPadding(),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        BackBar(onBack)
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 28.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.padding(bottom = 14.dp)) { picture() }
            Text(
                headline,
                Modifier.semantics { heading() },
                style = NyxType.headline,
                textAlign = TextAlign.Center,
            )
            Text(message, style = NyxType.message, color = Nyx.colors.muted, textAlign = TextAlign.Center)
            more()
        }
        Actions(actions)
    }
}

@Composable
internal fun Actions(actions: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(start = 24.dp, top = 8.dp, end = 24.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        content = actions,
    )
}
