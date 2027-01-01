package dev.nyx.android.home.wide

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.home.EditorPane
import dev.nyx.android.home.HomeColumn
import dev.nyx.android.home.HomeView
import dev.nyx.android.home.fadedUnless

private val ListWidth = 372.dp

/** An open foldable: the tabs as on a phone, and the pane that is open beside them. */
@Composable
internal fun TwoPaneHome(home: HomeView, slots: DetailSlots) {
    val (open, choose, isEditor) = rememberOpenPane(home.workspace)
    Row(Modifier.fillMaxSize()) {
        HomeColumn(home.choosingWith(choose), modifier = Modifier.width(ListWidth))
        UprightLine()
        Column(Modifier.weight(1f).fadedUnless(home.online)) {
            if (open != null) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 20.dp, end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TabName(open.tab, Modifier.weight(1f))
                    slots.menu(open)
                }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    CompositionLocalProvider(LocalNow provides home.now) { slots.single(open) }
                }
                slots.below(open)
            } else if (isEditor) {
                EditorPane(home.bottom)
            } else if (home.workspace?.hasPanes == true) {
                ClosedPane(home.bottom)
            }
        }
    }
}

/** The line between the tabs and what is beside them. */
@Composable
internal fun UprightLine() = Box(Modifier.width(1.dp).fillMaxHeight().background(Nyx.colors.line))
