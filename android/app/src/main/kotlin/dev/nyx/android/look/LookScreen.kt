package dev.nyx.android.look

import android.widget.Toast
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.nyx.android.R
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.RowDivider
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookLink
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.settings.ChoiceRow
import dev.nyx.android.settings.LookRefresh
import dev.nyx.android.settings.SettingsGroup
import dev.nyx.android.settings.SettingsStore
import dev.nyx.android.words.rememberWords
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What every look at the Mac shares. */
class Looks(val link: NyxLink, val inside: LookLink, val settings: SettingsStore)

private val TargetSaver = listSaver<LookTarget, Long>(
    save = { listOf(it.kind.ordinal.toLong(), it.id) },
    restore = { LookTarget(LookTarget.Kind.entries[it[0].toInt()], it[1]) },
)

/**
 * Pictures of [first], or of what the user looks at instead, while this is on the screen. Without [onBack] it stands
 * beside something else.
 */
@Composable
fun LookScreen(looks: Looks, first: LookTarget, bottom: Dp, onBack: (() -> Unit)?) {
    var target by rememberSaveable(first, stateSaver = TargetSaver) { mutableStateOf(first) }
    val model = viewModel(key = "look $target ${System.identityHashCode(looks.inside)}") { LookModel(looks.inside, target) }
    val state by model.state.collectAsStateWithLifecycle()
    val settings by looks.settings.settings.collectAsStateWithLifecycle()
    val workspace by looks.link.workspace.collectAsStateWithLifecycle()
    val connection by looks.link.state.collectAsStateWithLifecycle()
    val online = connection is LinkState.Connected
    val offers = rememberTargets(looks, online)
    val words = rememberWords()

    val owner = LocalLifecycleOwner.current
    LaunchedEffect(model, settings.lookRefresh, owner) {
        // In the background nothing is watched. It begins anew with the return.
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) { model.look(settings.lookRefresh.everyMs) }
    }
    // Without the Mac the page says only that. What was lost with it is told once it is back: a text may be there twice else.
    val untold = state.notDone != null && (!online || state.lost)
    LaunchedEffect(state.notDone, state.check, untold) {
        if (!untold && (state.notDone != null || state.check is Check.Failed)) {
            delay(NOT_DONE_MS)
            model.forgetNotDone()
        }
    }
    KeepAwake(state.live)
    val activity = LocalActivity.current
    DisposableEffect(model) {
        // A picture takes megabytes. It is kept only while the phone is turned.
        onDispose { if (activity?.isChangingConfigurations != true) model.forgetPicture() }
    }

    val offer = offers.now.valueOrNull()?.find { it.target == target }
    val name = lookName(target, offer, workspace, words)
    var sheet by rememberSaveable { mutableStateOf<Sheet?>(null) }
    LookPage(
        LookView(name, isPage(target, offer, workspace), state, everySecond(state.at), online),
        bottom,
        remember(model, onBack, looks) {
            LookActions(
                back = onBack,
                pick = {
                    offers.again()
                    sheet = Sheet.Targets
                },
                refresh = model::refresh,
                more = { sheet = Sheet.More },
                act = model::act,
                resume = model::resume,
                touched = model::touched,
                reconnect = looks.link::retry,
                forgetNotDone = model::forgetNotDone,
                takeUntyped = model::takeUntyped,
            )
        },
    )

    when (sheet) {
        null -> Unit
        Sheet.Targets -> TargetSheet(offers.now, workspace, target, onOpen = { target = it }, onDismiss = { sheet = null })
        Sheet.More -> MoreSheet(state, name, settings.lookRefresh, onRefresh = { sheet = Sheet.Refresh }, onDismiss = { if (sheet == Sheet.More) sheet = null })
        Sheet.Refresh -> RefreshSheet(settings.lookRefresh, looks.settings::chooseLookRefresh, onDismiss = { sheet = null })
    }
}

private enum class Sheet { Targets, More, Refresh }

/** What went wrong with a tap is read by then. */
private const val NOT_DONE_MS = 6_000L

/** The phone stays on while pictures come by themselves, which ends when nobody touches it for long. */
@Composable
private fun KeepAwake(live: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, live) {
        view.keepScreenOn = live
        onDispose { view.keepScreenOn = false }
    }
}

/** The time in milliseconds, for a line that counts seconds. It is also renewed with [data]. */
@Composable
private fun everySecond(data: Any?): Long {
    val owner = LocalLifecycleOwner.current
    val now by produceState(System.currentTimeMillis(), owner, data) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                value = System.currentTimeMillis()
                delay(1_000)
            }
        }
    }
    return now
}

class TargetsReading(val now: Loaded<List<LookOffer>>, val again: () -> Unit)

/** What can be looked at, read once and whenever the Mac is back or it is asked for again. */
@Composable
fun rememberTargets(looks: Looks, online: Boolean): TargetsReading {
    var now by remember(looks) { mutableStateOf<Loaded<List<LookOffer>>>(Loaded.Loading) }
    var tries by remember { mutableIntStateOf(0) }
    LaunchedEffect(looks, online, tries) {
        val read = looks.inside.targets().fold({ Loaded.Ready(it) }, { Loaded.Failed(it.message.orEmpty()) })
        // What was read before is better than nothing.
        if (read is Loaded.Ready || now !is Loaded.Ready) now = read
    }
    return TargetsReading(now) {
        if (now is Loaded.Failed) now = Loaded.Loading
        tries++
    }
}

@Composable
private fun MoreSheet(state: LookState, name: String, refresh: LookRefresh, onRefresh: () -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val file = state.file
    val saved = stringResource(R.string.look_saved)
    val notSaved = stringResource(R.string.look_not_saved)
    NyxSheet(onDismiss) { close ->
        ListCard {
            if (file != null && canSave) {
                ListRow(stringResource(R.string.look_save), glyph = Glyphs.Save, trailing = {}, onClick = {
                    scope.launch {
                        val done = context.saveToPhotos(file, name)
                        Toast.makeText(context, if (done) saved else notSaved, Toast.LENGTH_SHORT).show()
                        close {}
                    }
                })
                RowDivider(afterGlyph = true)
            }
            if (file != null) {
                ListRow(stringResource(R.string.look_share), glyph = Glyphs.Share, trailing = {}, onClick = {
                    scope.launch {
                        val share = context.shareIntent(file, name)
                        close { if (share != null) context.startActivity(share) }
                    }
                })
                RowDivider(afterGlyph = true)
            }
            ListRow(
                stringResource(R.string.settings_refresh),
                note = stringResource(refresh.label),
                glyph = Glyphs.Clock,
                onClick = { close(onRefresh) },
            )
        }
    }
}

@Composable
fun RefreshSheet(refresh: LookRefresh, onChoose: (LookRefresh) -> Unit, onDismiss: () -> Unit) =
    NyxSheet(onDismiss, stringResource(R.string.settings_refresh)) {
        SettingsGroup(null, Modifier.selectableGroup()) {
            for (choice in LookRefresh.entries) {
                if (choice.ordinal > 0) RowDivider()
                ChoiceRow(stringResource(choice.label), chosen = choice == refresh) { onChoose(choice) }
            }
        }
    }
