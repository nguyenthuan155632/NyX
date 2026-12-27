package dev.nyx.android.changes

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.changes.discard.DiscardSheets
import dev.nyx.android.changes.discard.DiscardedNote
import dev.nyx.android.design.Banner
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.diff.PageLayout
import dev.nyx.android.diff.PassingNote
import dev.nyx.android.diff.mark
import dev.nyx.android.diff.pageLayout
import dev.nyx.android.findings.ActionFlow
import dev.nyx.android.findings.AskIfAsked
import dev.nyx.android.findings.FindingCard
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.findings.PageActions
import dev.nyx.android.findings.act
import dev.nyx.android.findings.actionsOf
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.WhileShown
import dev.nyx.android.words.hours24
import dev.nyx.android.words.rememberWords

/**
 * The Git panel. [online] is false while the link is down: then what was read last can be read and nothing changed.
 * With room beside the files, the [findings] of a file stand in its diff.
 */
@Composable
fun ChangesScreen(
    model: ChangesModel,
    findings: FindingsModel,
    wraps: WrapStore,
    now: Long,
    online: Boolean,
    bottom: Dp,
    actions: PageActions,
    /** The Mac discards changes for a phone. */
    discards: Boolean = true,
) {
    val words = rememberWords()
    val wrap by wraps.wrap.collectAsStateWithLifecycle()
    // What is written for one repository is not committed in another.
    var committing by rememberSaveable(model.repo?.id) { mutableStateOf(false) }
    val discarding = model.discarding
    val askDiscard = if (discards) discarding::ask else null
    val activity = LocalActivity.current
    // Who comes back later does not find a button for what they no longer have in mind.
    DisposableEffect(discarding) {
        onDispose { if (activity?.isChangingConfigurations != true) discarding.forget() }
    }
    WhileShown(model.shown)
    WhileShown(findings.shown)
    val status = model.status as? Loaded.Ready
    val connected = online && status?.stale != true
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val layout = pageLayout(maxWidth, maxHeight)
        val width = maxWidth
        val groups = model.groups
        val list = rememberLazyListState()
        val fill = layout == PageLayout.Low || layout == PageLayout.One && model.open != null
        LaunchedEffect(fill) { actions.fillScreen(fill) }
        BackHandler(layout == PageLayout.One && model.open != null, model::close)

        val offline: @Composable () -> Unit = {
            if (!connected) {
                val text = offlineText(status?.readAt, words, hours24())
                Banner(text, Glyphs.Offline, Tone.Problem, UnderBar, stringResource(R.string.retry), actions.retry)
            }
        }
        val listPage: @Composable (Modifier) -> Unit = { modifier ->
            val narrow = layout.listWidth(width) < 300.dp
            val commit = { committing = true }
            ListPage(model, layout, connected, list, bottom, actions.leave, commit, offline, modifier, narrow, askDiscard)
        }
        val diffPage: @Composable (FileKey) -> Unit = { key ->
            groups.all.find { it.key == key }?.let { file ->
                val inside = if (layout == PageLayout.Roomy) findings.at(model.repo?.id, file.path) else emptyList()
                DiffPage(
                    model,
                    file,
                    layout,
                    connected,
                    wrap,
                    wraps::choose,
                    bottom,
                    remember(inside) { inside.map { it.mark() } },
                    if (layout == PageLayout.One) offline else ({}),
                    askDiscard,
                ) { id ->
                    inside.find { it.id == id }?.let { finding ->
                        FindingCard(finding, now, Modifier.padding(12.dp)) {
                            ActionFlow(actionsOf(finding), connected) { findings.act(it, finding) }
                        }
                    }
                }
            }
        }

        if (layout == PageLayout.One) {
            LaunchedEffect(Unit) { model.narrow() }
            AnimatedContent(
                model.open,
                transitionSpec = { fadeIn(tween(180)) togetherWith fadeOut(tween(120)) },
                contentKey = { it != null },
                label = "file",
            ) { open -> if (open == null) listPage(Modifier.fillMaxSize()) else diffPage(open) }
        } else {
            val first = groups.all.firstOrNull()?.key
            LaunchedEffect(model.open == null, first) { if (model.open == null && first != null) model.fill(first) }
            Row(Modifier.fillMaxSize()) {
                listPage(if (first != null) Modifier.width(layout.listWidth(width)) else Modifier.weight(1f))
                if (first != null) {
                    Box(Modifier.width(1.dp).fillMaxHeight().background(Nyx.colors.line))
                    Box(Modifier.weight(1f)) { model.open?.let { diffPage(it) } }
                }
            }
        }
        val note = (model.note ?: findings.note)?.text(words)
        val discarded = discarding.last?.takeIf { !discarding.told && it.repo == model.repo?.id && !committing }
        if (discarded != null) {
            DiscardedNote(
                discarded,
                connected && !discarding.busy,
                model::undoDiscard,
                discarding::wasTold,
                // Over the buttons at the bottom: it stays for a while, and Undo must not lie where Commit is.
                Modifier.align(Alignment.BottomCenter).padding(bottom = bottom + if (layout == PageLayout.Low) 0.dp else 76.dp),
            )
        }
        PassingNote(
            note.takeIf { !committing && discarded == null },
            {
                model.note = null
                findings.note = null
            },
            Modifier.align(Alignment.BottomCenter).padding(bottom = bottom),
        )
    }

    val repo = model.repo
    if (committing && repo != null) CommitSheet(model, repo, online) { committing = false }
    AskIfAsked(findings, online)
    DiscardSheets(discarding, { id -> model.repos.find { it.id == id }?.name }, connected)
}
