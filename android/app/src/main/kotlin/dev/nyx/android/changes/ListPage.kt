package dev.nyx.android.changes

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.diff.DiffGlyphs
import dev.nyx.android.diff.MiddleMessage
import dev.nyx.android.diff.PageLayout
import dev.nyx.android.diff.Pill
import dev.nyx.android.diff.PillSize
import dev.nyx.android.diff.diffColors
import dev.nyx.android.link.Loaded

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
) {
    val low = layout == PageLayout.Low
    val groups = model.groups
    val hasFiles = groups.all.isNotEmpty()
    val chooser: @Composable (Modifier) -> Unit = { place ->
        model.repo?.let { RepoChooser(it, model.repos, place, model::choose) }
    }
    Column(modifier) {
        if (low) {
            LowTitle(groups.staged.size, online && groups.staged.isNotEmpty(), onLeave, onCommit)
        } else {
            Text(
                "Changes",
                Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 10.dp).semantics { heading() },
                style = if (layout == PageLayout.One) NyxType.headline else NyxType.title,
            )
        }
        offline()
        PullToRefreshBox(
            model.refreshing,
            { if (online) model.refresh() },
            Modifier.weight(1f).fillMaxWidth(),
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
                    // Where height is short the files come first.
                    below = { if (low) item(key = "repository") { chooser(Modifier.padding(top = 16.dp)) } },
                ) {
                    if (!low) item(key = "repository") { chooser(Modifier.padding(top = 4.dp)) }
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
                    WithoutFiles(model, online)
                }
            }
        }
        if (hasFiles && !low) CommitBar(model, layout, online, bottom, onCommit)
    }
}

/** On a phone that lies on its side the button to commit stands beside the title. */
@Composable
private fun LowTitle(staged: Int, enabled: Boolean, onLeave: () -> Unit, onCommit: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 6.dp, end = 14.dp, top = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphButton(Glyphs.Back, "Back", onLeave)
        Text("Changes", Modifier.weight(1f).semantics { heading() }, style = NyxType.question, maxLines = 1)
        Pill(
            if (staged == 0) "Commit" else "Commit $staged",
            onCommit,
            size = PillSize.Small,
            enabled = enabled,
        )
    }
}

@Composable
private fun CommitBar(model: ChangesModel, layout: PageLayout, online: Boolean, bottom: Dp, onCommit: () -> Unit) {
    val staged = model.groups.staged.size
    val roomy = layout == PageLayout.Roomy
    val ready = staged > 0 && !model.committing && (!roomy || commitMessage(model.message) != null)
    Column(if (roomy) Modifier.imePadding() else Modifier) {
        Divider()
        Column(
            Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (roomy) MessageField(model.message, model::type, enabled = online)
            Pill(
                when {
                    !online -> "Commit when the Mac is back"
                    model.committing -> "Committing"
                    else -> commitLabel(staged)
                },
                if (roomy) model::commit else onCommit,
                Modifier.fillMaxWidth(),
                enabled = online && ready,
            )
        }
    }
}

/** What stands in place of the files. */
@Composable
private fun WithoutFiles(model: ChangesModel, online: Boolean) {
    val colors = Nyx.colors
    val soft = diffColors
    val repo = model.repo
    if (repo == null) {
        MiddleMessage(
            DiffGlyphs.Folder,
            colors.sunken,
            colors.muted,
            "No repository",
            "Open a tab in a folder with a Git repository on your Mac, and its changes show up here.",
        )
        return
    }
    when (val status = model.status) {
        Loaded.Loading -> FileBones(Modifier.padding(top = 10.dp))
        is Loaded.Failed ->
            MiddleMessage(DiffGlyphs.Again, soft.softBad, colors.bad, "Can’t read the changes", status.message) {
                Pill("Try again", model::refresh, Modifier.fillMaxWidth(), enabled = online && !model.refreshing)
            }
        is Loaded.Ready -> Box {
            MiddleMessage(
                DiffGlyphs.Done,
                soft.softGood,
                colors.good,
                "Nothing to commit",
                "Everything on ${repo.branch ?: "this commit"} is committed.",
            )
        }
    }
}
