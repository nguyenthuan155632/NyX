package dev.nyx.android.attach

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.core.content.IntentCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.Feature
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Workspace
import dev.nyx.android.notify.OpenRequest
import kotlinx.coroutines.flow.MutableStateFlow

/** Something another app shared. A picture is made ready for the Mac, and anything else goes as it is. */
data class Incoming(val uri: Uri, val isPicture: Boolean)

/**
 * The pictures and files another app shared, or null when [intent] is about something else. [typeOf] tells what each is
 * when there are several kinds.
 */
fun incomingFiles(intent: Intent?, typeOf: (Uri) -> String?): List<Incoming>? {
    if (intent == null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    val uris = when (intent.action) {
        // A text without a file may be a link to pair with.
        Intent.ACTION_SEND -> listOf(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java) ?: return null)
        Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
        else -> return null
    }
    val all = intent.type.orEmpty()
    // Anything else could lead to a file of this app.
    return uris.filter { it.scheme == ContentResolver.SCHEME_CONTENT }.map { uri ->
        Incoming(uri, isPicture((if ('*' in all && !all.startsWith("image/")) null else all.ifEmpty { null }) ?: typeOf(uri)))
    }
}

/** A drawing made of lines is one that Android does not read. */
private fun isPicture(type: String?): Boolean = type?.startsWith("image/") == true && type != "image/svg+xml"

/** Where a picture or a file can go. */
data class Place(val window: Long, val tab: Long, val title: String, val pane: Pane) {
    val isAgent: Boolean get() = pane.kind == Pane.Kind.Agent
}

/** The panes that take [count] pictures and files, the agents first. A terminal gets a path, and takes one at a time. */
internal fun placesFor(workspace: Workspace?, count: Int, agents: Boolean): List<Place> {
    val all = workspace?.windows.orEmpty().flatMap { window ->
        window.tabs.flatMap { tab -> tab.panes.map { Place(window.id, tab.id, tab.title, it) } }
    }.filter { !it.pane.isKept }
    val terminals = all.filter { it.pane.kind == Pane.Kind.Shell || it.pane.kind == Pane.Kind.Command || it.isAgent && !agents }
    return (if (agents) all.filter { it.isAgent } else emptyList()) + if (count == 1) terminals else emptyList()
}

/** What the sheet for shared files knows of the Mac. */
internal enum class Reach { NoMac, Away, TakesNone, TakesPictures, Takes }

/** Asks to whom the pictures and files in [incoming] go. [onAgent] and [onTerminal] take them, and [onOpen] leads there. */
@Composable
fun SharedFilesHost(
    link: NyxLink,
    incoming: MutableStateFlow<List<Incoming>>,
    onAgent: (pane: Long, List<Incoming>) -> Unit,
    onTerminal: (pane: Long, Incoming) -> Unit,
    onOpen: (OpenRequest) -> Unit,
) {
    val shared = incoming.collectAsStateWithLifecycle().value.ifEmpty { return }
    val state by link.state.collectAsStateWithLifecycle()
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val features by link.features.collectAsStateWithLifecycle()
    val limits by link.limits.collectAsStateWithLifecycle()
    val agents = Feature.Agents in features.orEmpty()
    val reach = when {
        state is LinkState.Reconnecting -> Reach.Away
        state !is LinkState.Connected -> Reach.NoMac
        features == null || workspace == null -> Reach.Away
        Feature.Uploads !in features.orEmpty() -> Reach.TakesNone
        limits.file == null && shared.any { !it.isPicture } -> Reach.TakesPictures
        else -> Reach.Takes
    }
    SharedFilesSheet(
        shared.size,
        shared.all { it.isPicture },
        reach,
        placesFor(workspace, shared.size, agents),
        onChoose = { place ->
            if (place.isAgent && agents) {
                onAgent(place.pane.id, shared)
                onOpen(OpenRequest.Agent(place.window, place.tab, place.pane.id))
            } else {
                onTerminal(place.pane.id, shared.first())
                onOpen(OpenRequest.Terminal(place.window, place.tab, place.pane.id))
            }
        },
        onDismiss = { incoming.compareAndSet(shared, emptyList()) },
    )
}

@Composable
internal fun SharedFilesSheet(count: Int, pictures: Boolean, reach: Reach, places: List<Place>, onChoose: (Place) -> Unit, onDismiss: () -> Unit) =
    NyxSheet(onDismiss, pluralStringResource(if (pictures) R.plurals.attach_share_title else R.plurals.attach_share_files, count, count)) { close ->
        val none = when {
            reach == Reach.NoMac -> R.string.attach_share_no_mac
            reach == Reach.Away -> R.string.attach_share_away
            reach == Reach.TakesNone -> R.string.attach_share_none
            reach == Reach.TakesPictures -> R.string.attach_no_files
            places.isEmpty() -> R.string.attach_share_no_place
            else -> null
        }
        if (none != null) {
            Text(stringResource(none), style = NyxType.note, color = Nyx.colors.muted)
            NyxButton(stringResource(R.string.done), { close {} }, Modifier.fillMaxWidth())
        } else {
            ListCard {
                places.forEachIndexed { index, place ->
                    if (index > 0) RowDivider(afterGlyph = true)
                    ListRow(
                        place.pane.name,
                        note = place.title,
                        glyph = if (place.isAgent) Glyphs.Chat else Glyphs.Prompt,
                        onClick = { close { onChoose(place) } },
                    )
                }
            }
        }
    }
