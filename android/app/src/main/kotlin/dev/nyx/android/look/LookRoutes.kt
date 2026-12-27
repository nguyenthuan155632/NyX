package dev.nyx.android.look

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavController
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import androidx.navigation.toRoute
import dev.nyx.android.AppContainer
import dev.nyx.android.R
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.Pane
import dev.nyx.android.main.NotYet
import dev.nyx.android.main.backFrom
import dev.nyx.android.main.currentTime
import dev.nyx.android.main.from
import dev.nyx.android.notify.TellOpenNotes
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

@Serializable
data object LookListRoute

/** One target, see [LookTarget]. */
@Serializable
data class LookRoute(val kind: String, val id: Long)

/** Everything the Mac sent. [note] is the one to open, 0 for none. */
@Serializable
data class NotesRoute(val note: Long = 0)

fun NavController.toLook(target: LookTarget) = navigate(LookRoute(target.kind.name, target.id)) { launchSingleTop = true }

/** The pages about what is on the Mac. [openPane] leads from a note to where it comes from. */
fun NavGraphBuilder.lookPages(
    nav: NavHostController,
    container: AppContainer,
    looks: Looks,
    pictures: Pictures,
    bottom: Dp,
    has: () -> Boolean,
    openPane: (window: Long, tab: Long, pane: Pane) -> Unit,
) {
    composable<LookListRoute> { entry ->
        val back = nav.backFrom(entry)
        if (!has()) return@composable NoLookYet(bottom, back)
        val connection by looks.link.state.collectAsStateWithLifecycle()
        val workspace by looks.link.workspace.collectAsStateWithLifecycle()
        val targets = rememberTargets(looks, connection is LinkState.Connected)
        LookListPage(targets.now, workspace, bottom, back, targets.again) { nav.from(entry) { nav.toLook(it) } }
    }
    composable<LookRoute> { entry ->
        val back = nav.backFrom(entry)
        if (!has()) return@composable NoLookYet(bottom, back)
        val route = entry.toRoute<LookRoute>()
        LookScreen(looks, LookTarget(LookTarget.Kind.valueOf(route.kind), route.id), bottom, back)
    }
    composable<NotesRoute> { entry ->
        val back = nav.backFrom(entry)
        if (!has()) return@composable NoLookYet(bottom, back)
        TellOpenNotes(container.notices)
        val connection by looks.link.state.collectAsStateWithLifecycle()
        val workspace by looks.link.workspace.collectAsStateWithLifecycle()
        val notes by looks.inside.notes.collectAsStateWithLifecycle()
        val scope = rememberCoroutineScope()
        val open: (Long, Long, Pane) -> Unit = { window, tab, pane ->
            nav.from(entry) {
                if (pane.kind == Pane.Kind.Web) nav.toLook(LookTarget(LookTarget.Kind.Pane, pane.id)) else openPane(window, tab, pane)
            }
        }
        NotesPage(
            notes,
            workspace,
            pictures,
            online = connection is LinkState.Connected,
            now = currentTime(notes),
            bottom = bottom,
            actions = NotesActions(back, open, clear = { scope.launch { looks.inside.clearNotes() } }),
            first = entry.toRoute<NotesRoute>().note.takeIf { it != 0L },
        )
    }
}

/** For a Mac that sends no pictures. */
@Composable
private fun NoLookYet(bottom: Dp, onBack: () -> Unit) = Column(Modifier.fillMaxSize()) {
    BackBar(onBack) { Text(stringResource(R.string.look_at_mac), style = NyxType.barTitle) }
    Box(Modifier.weight(1f)) { NotYet(Glyphs.Read, R.string.look_not_yet, bottom) }
}
