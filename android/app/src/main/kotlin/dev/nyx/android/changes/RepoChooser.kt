package dev.nyx.android.changes

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.diff.DiffType
import dev.nyx.android.diff.OptionRow
import dev.nyx.android.link.Repo

/** The repository that is shown and its branch. The name opens a list of those of the open tabs. */
@Composable
fun RepoChooser(repo: Repo, repos: List<Repo>, modifier: Modifier = Modifier, onChoose: (String) -> Unit) {
    val colors = Nyx.colors
    var choosing by rememberSaveable { mutableStateOf(false) }
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val shape = RoundedCornerShape(16.dp)
        Row(
            Modifier
                .widthIn(max = 220.dp)
                .heightIn(min = 48.dp)
                .clip(shape)
                .background(colors.card)
                .border(1.dp, colors.line, shape)
                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.changes_choose_repo)) { choosing = true }
                .padding(horizontal = 15.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GlyphIcon(Glyphs.Folder, 18.dp, colors.muted)
            Text(
                repo.name,
                Modifier.weight(1f, fill = false),
                style = NyxType.paneName,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            GlyphIcon(Glyphs.Down, 15.dp, colors.muted)
        }
        Row(
            Modifier.weight(1f),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GlyphIcon(Glyphs.Branch, 16.dp, colors.muted, description = stringResource(R.string.home_branch))
            Text(
                repo.branch ?: stringResource(R.string.changes_detached),
                style = DiffType.branch,
                color = colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }

    if (choosing) {
        NyxSheet({ choosing = false }, stringResource(R.string.changes_which_repo)) { close ->
            for (it in repos) {
                OptionRow(it.name, listOfNotNull(it.folder, it.branch).joinToString(), it.id == repo.id) {
                    close { onChoose(it.id) }
                }
            }
        }
    }
}
