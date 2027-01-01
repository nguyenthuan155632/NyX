package dev.nyx.android.home.tabs

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.PlainKeyboard
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.Space
import dev.nyx.android.diff.cardRow
import dev.nyx.android.diff.insideCard
import dev.nyx.android.settings.ChoiceRow

/** The title of what took the place of the sheet's content, and the way back to that. */
@Composable
internal fun SheetStep(title: String, onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    Row(Modifier.offset(x = (-12).dp), verticalAlignment = Alignment.CenterVertically) {
        GlyphButton(Glyphs.Back, stringResource(R.string.back), onBack)
        Text(title, Modifier.semantics { heading() }, style = NyxType.sheetTitle)
    }
}

/**
 * The choices for one thing. A tap takes one. Many of them have a field to search them, and the list then keeps its height while
 * it gets shorter. It scrolls by itself, so the sheet must not.
 */
@Composable
internal fun ColumnScope.PickList(
    offers: List<Offer>,
    chosen: String?,
    /** What is none of them comes first: the program decides. Not for a folder, as a session is always somewhere. */
    canBeUnset: Boolean,
    search: String,
    onAdd: (() -> Unit)?,
    onChoose: (String?) -> Unit,
) {
    var typed by rememberSaveable { mutableStateOf("") }
    val many = offers.size >= MANY_OFFERS
    // A list may not have a key twice, and what the Mac says is not to be trusted with that.
    val found = remember(offers, typed, many) { (if (many && typed.isNotBlank()) offers.filter { it.has(typed) } else offers).distinctBy { it.id } }
    val searches = many && typed.isNotBlank()
    val rows: List<Offer?> = remember(found, canBeUnset, searches) { if (canBeUnset && !searches) listOf(null) + found else found }
    // What is chosen is in view, with something above it that says that there is more.
    val list = rememberLazyListState((rows.indexOfFirst { it?.id == chosen } - 2).coerceAtLeast(0))

    if (many) {
        // Names are no words, and a keyboard that makes some of them finds nothing.
        PlainKeyboard {
            NyxField(
                typed,
                {
                    typed = it
                    list.requestScrollToItem(0)
                },
                search,
                search,
                height = Space.touch,
                options = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
                fill = Nyx.colors.background,
            )
        }
    }
    LazyColumn(Modifier.weight(1f, fill = many).fillMaxWidth().testTag("offers").selectableGroup(), list) {
        itemsIndexed(rows, key = { _, it -> it?.id ?: "unset" }, contentType = { _, _ -> "offer" }) { index, offer ->
            val first = index == 0
            val last = index == rows.lastIndex
            Box(Modifier.cardRow(first, last).insideCard(first, last)) {
                if (!first) RowDivider()
                if (offer == null) {
                    ChoiceRow(stringResource(R.string.session_unset), stringResource(R.string.session_unset_note), chosen == null) { onChoose(null) }
                } else {
                    ChoiceRow(offer.name, offer.quietly(), offer.id == chosen) { onChoose(offer.id) }
                }
            }
        }
        if (rows.isEmpty()) {
            item(key = "none") {
                Text(
                    stringResource(R.string.session_none_found, typed.trim()),
                    Modifier.padding(4.dp).semantics { liveRegion = LiveRegionMode.Polite },
                    style = NyxType.note,
                    color = Nyx.colors.muted,
                )
            }
        }
    }
    // While something is searched and found the room is for that.
    if (onAdd != null && (!searches || found.isEmpty())) {
        ListCard {
            ListRow(
                stringResource(R.string.projects_add_from_session),
                note = if (offers.all { it.isOpen }) stringResource(R.string.projects_hint) else null,
                glyph = Glyphs.Plus,
                onClick = onAdd,
            )
        }
    }
}

@Composable
private fun Offer.quietly(): String? = when {
    !isOpen -> note
    note == null -> stringResource(R.string.session_folder_open)
    else -> stringResource(R.string.agent_info_and, note, stringResource(R.string.session_folder_open))
}
