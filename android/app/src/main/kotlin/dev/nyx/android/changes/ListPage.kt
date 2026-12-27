package dev.nyx.android.changes

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.changes.discard.UndoRow
import dev.nyx.android.changes.discard.WorkRow
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Divider
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tone
import dev.nyx.android.design.Typing
import dev.nyx.android.design.dragEnds
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.design.typedInto
import dev.nyx.android.diff.PageLayout
import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.Loaded
import dev.nyx.android.words.rememberWords

/** The repository, its changed files, and the way to commit them. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ListPage(
    model: ChangesModel,
    layout: PageLayout,
    online: Boolean,
    list: LazyListState,
    bottom: Dp,
    onLeave: () -> Unit,
    onCommit: () -> Unit,
    offline: @Composable () -> Unit,
    modifier: Modifier,
    narrow: Boolean = false,
    /** Null when the Mac discards nothing for a phone. */
    onDiscard: ((ChangedFile) -> Unit)? = null,
) {
    val typing = rememberTyping()
    val low = layout == PageLayout.Low
    val groups = model.groups
    val hasFiles = groups.all.isNotEmpty()
    val chooser: @Composable (Modifier) -> Unit = { place ->
        model.repo?.let { RepoChooser(it, model.repos, place, model::choose) }
    }
    val discarding = model.discarding
    val last = discarding.last?.takeIf { it.repo == model.repo?.id }
    val work = discarding.work
    val undo: (@Composable (Modifier) -> Unit)? = when {
        work != null -> ({ place -> WorkRow(work, place) })
        last != null -> ({ place -> UndoRow(last, online, model::undoDiscard, place) })
        else -> null
    }
    Column(modifier.restsHere(typing)) {
        if (low) {
            LowTitle(groups.staged.size, online && groups.staged.isNotEmpty(), onLeave, onCommit)
        } else {
            Text(
                stringResource(R.string.main_changes),
                Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 10.dp).semantics { heading() },
                style = if (layout == PageLayout.One) NyxType.headline else NyxType.title,
            )
        }
        offline()
        PullToRefreshBox(
            model.refreshing,
            { if (online) model.refresh() },
            Modifier.weight(1f).fillMaxWidth().dragEnds(typing),
        ) {
            if (hasFiles) {
                FileList(
                    groups,
                    online,
                    model.open.takeIf { layout != PageLayout.One },
                    list,
                    if (low) {
                        PaddingValues(start = 6.dp, end = 14.dp, bottom = bottom)
                    } else {
                        PaddingValues(horizontal = 16.dp)
                    },
                    model::open,
                    model::move,
                    narrow = narrow,
                    onDiscard = onDiscard,
                    onDiscardAll = discarding::askAll,
                    // Where height is short the files come first.
                    below = {
                        if (groups.all.size >= MOST_FILES) item(key = "cut") {
                            Text(stringResource(R.string.changes_cut, MOST_FILES), Modifier.padding(top = 16.dp), style = NyxType.small, color = Nyx.colors.muted)
                        }
                        if (low) item(key = "repository") { chooser(Modifier.padding(top = 16.dp)) }
                    },
                ) {
                    if (!low) item(key = "repository") { chooser(Modifier.padding(top = 4.dp)) }
                    if (undo != null) item(key = "undo") { undo(Modifier.padding(top = 8.dp)) }
                    model.refusal?.let { refusal ->
                        item(key = "refusal") {
                            RefusedCard(
                                refusal,
                                model.repo?.agent,
                                online && !model.committing,
                                model::askToMend,
                                model::commit,
                                Modifier.padding(top = 12.dp),
                            )
                        }
                    }
                }
            } else {
                Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
                    chooser(Modifier.padding(top = 4.dp).alpha(if (online) 1f else 0.6f))
                    undo?.invoke(Modifier.padding(top = 8.dp))
                    WithoutFiles(model, online)
                }
            }
        }
        if (hasFiles && !low) CommitBar(model, layout, online, bottom, typing, onCommit)
    }
}

/** The Mac tells no more of them, and does not say how many there are. */
private const val MOST_FILES = 5_000

/** On a phone that lies on its side the button to commit stands beside the title. */
@Composable
private fun LowTitle(staged: Int, enabled: Boolean, onLeave: () -> Unit, onCommit: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 6.dp, end = 14.dp, top = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphButton(Glyphs.Back, stringResource(R.string.back), onLeave)
        Text(stringResource(R.string.main_changes), Modifier.weight(1f).semantics { heading() }, style = NyxType.question, maxLines = 1)
        NyxButton(
            if (staged == 0) stringResource(R.string.changes_commit) else stringResource(R.string.changes_commit_count, staged),
            onCommit,
            size = ButtonSize.Small,
            enabled = enabled,
        )
    }
}

@Composable
private fun CommitBar(model: ChangesModel, layout: PageLayout, online: Boolean, bottom: Dp, typing: Typing, onCommit: () -> Unit) {
    val staged = model.groups.staged.size
    val roomy = layout == PageLayout.Roomy
    val ready = staged > 0 && !model.committing && (!roomy || commitMessage(model.message) != null)
    Column(if (roomy) Modifier.imePadding() else Modifier) {
        Divider()
        Column(
            Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (roomy) MessageField(model.message, model::type, Modifier.typedInto(typing, online), enabled = online)
            NyxButton(
                when {
                    !online -> stringResource(R.string.changes_commit_later)
                    model.committing -> stringResource(R.string.changes_committing)
                    else -> commitLabel(staged, rememberWords())
                },
                if (roomy) ({ typing.putAway(); model.commit() }) else onCommit,
                Modifier.fillMaxWidth(),
                enabled = online && ready,
            )
        }
    }
}

/** What stands in place of the files. */
@Composable
private fun WithoutFiles(model: ChangesModel, online: Boolean) {
    val repo = model.repo
    if (repo == null && !model.reposRead) {
        if (online) return FileBones(Modifier.padding(top = 10.dp))
        return EmptyState(Glyphs.Folder, stringResource(R.string.changes_unread), stringResource(R.string.changes_unread_text), tone = Tone.Quiet)
    }
    if (repo == null) {
        EmptyState(
            Glyphs.Folder,
            stringResource(R.string.changes_no_repo),
            stringResource(R.string.changes_no_repo_text),
            tone = Tone.Quiet,
        )
        return
    }
    when (val status = model.status) {
        Loaded.Loading -> FileBones(Modifier.padding(top = 10.dp))
        is Loaded.Failed ->
            EmptyState(Glyphs.Refresh, stringResource(R.string.changes_unreadable), status.message, tone = Tone.Problem) {
                NyxButton(stringResource(R.string.try_again), model::refresh, Modifier.fillMaxWidth(), enabled = online && !model.refreshing)
            }
        is Loaded.Ready -> EmptyState(
            Glyphs.Yes,
            stringResource(R.string.changes_none),
            repo.branch?.let { stringResource(R.string.changes_none_text, it) } ?: stringResource(R.string.changes_none_text_detached),
            tone = Tone.Finished,
        )
    }
}
