package dev.nyx.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider

@Composable
fun KeyRowScreen(row: KeyRow, bottom: Dp, onBack: () -> Unit, onChange: ((KeyRow) -> KeyRow) -> Unit) {
    var touched by rememberSaveable { mutableStateOf<Key?>(null) }
    fun edit(change: (List<Key>) -> List<Key>) = onChange { it.copy(keys = change(it.keys)) }

    Column {
        PageBar(stringResource(R.string.settings_key_row), onBack)
        // On a tall screen the last button stands at the bottom edge, on a low one it scrolls with the rest.
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            Column(
                Modifier
                    .widthIn(max = 640.dp)
                    .verticalScroll(rememberScrollState())
                    .heightIn(min = maxHeight)
                    .padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 10.dp + bottom),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(Modifier.padding(bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    Text(
                        stringResource(R.string.settings_keys_text),
                        Modifier.padding(horizontal = 4.dp),
                        style = NyxType.note.copy(fontSize = 15.5.sp, lineHeight = 22.sp),
                        color = Nyx.colors.muted,
                    )
                    MovableKeys(row.keys, onMove = { key, to -> edit { it.withKeyAt(key, to) } }, onTap = { touched = it })
                    AddKeys(row.keys) { key -> edit { it.withKey(key) } }
                    SettingsGroup(null) {
                        SwitchRow(stringResource(R.string.settings_repeat_arrows), on = row.repeatArrows) { on ->
                            onChange { it.copy(repeatArrows = on) }
                        }
                        RowDivider()
                        SwitchRow(stringResource(R.string.settings_buzz), on = row.buzz) { on -> onChange { it.copy(buzz = on) } }
                    }
                }
                NyxButton(
                    stringResource(R.string.settings_standard_keys),
                    { edit { Key.Standard } },
                    Modifier.fillMaxWidth(),
                    ButtonLook.Outlined,
                )
            }
        }
    }
    touched?.let { key ->
        KeySheet(
            key,
            row.keys,
            onMove = { to -> edit { it.withKeyAt(key, to) } },
            onRemove = { edit { it.withoutKey(key) } },
            onDismiss = { touched = null },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddKeys(keys: List<Key>, onAdd: (Key) -> Unit) {
    val left = keysToAdd(keys)
    if (left.isEmpty()) return
    val full = keys.size >= MostKeys
    Text(
        if (full) stringResource(R.string.settings_keys_full) else stringResource(R.string.settings_add_key),
        Modifier.padding(start = 4.dp, end = 4.dp, top = 6.dp).semantics { heading() },
        style = NyxType.label,
        color = Nyx.colors.muted,
    )
    val colors = Nyx.colors
    val shape = RoundedCornerShape(14.dp)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (key in left) {
            val add = stringResource(R.string.settings_key_add, stringResource(key.spoken))
            Box(
                Modifier
                    .height(48.dp)
                    .widthIn(min = 48.dp)
                    .clip(shape)
                    .background(if (full) colors.sunken else colors.card)
                    .border(1.dp, colors.line, shape)
                    .clickable(enabled = !full, role = Role.Button) { onAdd(key) }
                    .semantics { contentDescription = add }
                    .padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) { KeyFace(key, 15.sp, if (full) colors.muted else colors.ink) }
        }
    }
}

/** Does without dragging what dragging does, and takes the key out. */
@Composable
private fun KeySheet(
    key: Key,
    keys: List<Key>,
    onMove: (Int) -> Unit,
    onRemove: () -> Unit,
    onDismiss: () -> Unit,
) = NyxSheet(onDismiss) { close ->
    val at = keys.indexOf(key)
    Text(stringResource(R.string.settings_key_named, stringResource(key.spoken)), Modifier.semantics { heading() }, style = NyxType.question)
    Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        NyxButton(stringResource(R.string.settings_key_left), { onMove(at - 1) }, Modifier.fillMaxWidth(), ButtonLook.Outlined, enabled = at > 0)
        NyxButton(
            stringResource(R.string.settings_key_right),
            { onMove(at + 1) },
            Modifier.fillMaxWidth(),
            ButtonLook.Outlined,
            enabled = at in 0 until keys.lastIndex,
        )
        if (keys.size > 1) DangerButton(stringResource(R.string.settings_key_out)) { close(onRemove) }
    }
}
