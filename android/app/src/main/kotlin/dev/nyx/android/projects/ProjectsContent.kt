package dev.nyx.android.projects

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.PlainKeyboard
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.home.tabs.Refusal
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.ProjectFolder
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.settings.SettingsPage
import dev.nyx.android.words.rememberWords

/** The page of the settings. */
@Composable
fun ProjectsScreen(model: ProjectsModel, online: Boolean, bottom: Dp, onBack: () -> Unit) =
    SettingsPage(stringResource(R.string.projects_title), bottom, onBack) { ProjectsContent(model, online) }

/** The folders with projects, and the field for one more. It is the same on its page and in the sheet for a new session. */
@Composable
fun ColumnScope.ProjectsContent(model: ProjectsModel, online: Boolean, fill: Color = Nyx.colors.card) {
    LaunchedEffect(model, online) { model.read() }
    DisposableEffect(model) {
        model.inView = true
        onDispose { model.inView = false }
    }
    val refused = model.refused
    // Another phone may have been faster, and then there is no row for it.
    val inRow = refused?.id?.takeIf { id -> model.all.valueOrNull()?.folders.orEmpty().any { it.id == id } }
    Text(stringResource(R.string.projects_text), style = NyxType.note, color = Nyx.colors.muted)
    AddField(model, online, fill)
    if (inRow == null) Refusal(if (refused?.id == null) refused?.why else refused.named(rememberWords()))
    when (val all = model.all) {
        Loaded.Loading -> repeat(2) { SkeletonBar(60.dp, Modifier.fillMaxWidth()) }
        is Loaded.Failed -> {
            Text(all.message, style = NyxType.note, color = Nyx.colors.muted)
            NyxButton(stringResource(R.string.try_again), model::readAgain, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
        is Loaded.Ready -> if (all.value.folders.isNotEmpty()) {
            ListCard {
                all.value.folders.forEachIndexed { index, folder ->
                    if (index > 0) RowDivider()
                    FolderRow(folder, refused?.why.takeIf { folder.id == inRow }, free = online && !model.busy) { model.remove(folder) }
                }
            }
        }
    }
}

@Composable
private fun AddField(model: ProjectsModel, online: Boolean, fill: Color) = Row(
    horizontalArrangement = Arrangement.spacedBy(10.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val free = online && !model.busy
    Column(Modifier.weight(1f)) {
        PlainKeyboard {
            NyxField(
                model.path,
                model::type,
                stringResource(R.string.projects_path),
                stringResource(R.string.projects_path_such_as),
                options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
                actions = KeyboardActions(onDone = { if (free) model.add() }),
                fill = fill,
            )
        }
    }
    NyxButton(stringResource(R.string.projects_add), model::add, size = ButtonSize.Main, enabled = free && model.path.isNotBlank())
}

@Composable
private fun FolderRow(folder: ProjectFolder, refused: String?, free: Boolean, onRemove: () -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val colors = Nyx.colors
    Column(Modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
        Text(folder.label, style = NyxType.listTitle)
        folder.count?.let { Text(pluralStringResource(R.plurals.projects_count, it, it), style = NyxType.listNote, color = colors.muted) }
        folder.error?.let { Text(it, style = NyxType.listNote, color = colors.bad) }
        if (folder.isOnMac) Text(stringResource(R.string.projects_on_mac), style = NyxType.listNote, color = colors.muted)
        Refusal(refused)
    }
    if (folder.canRemove) {
        RoundButton(Glyphs.Cross, stringResource(R.string.projects_remove, folder.label), onRemove, Modifier.alpha(if (free) 1f else 0.4f), enabled = free)
    }
}
