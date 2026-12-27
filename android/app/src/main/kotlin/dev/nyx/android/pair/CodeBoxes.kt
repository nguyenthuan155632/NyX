package dev.nyx.android.pair

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalTextToolbar
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/**
 * Six boxes over one text field. One field keeps the keyboard, deletion and paste ordinary; [CodeEntry] decides
 * what each of them does to the boxes. [alone] on a screen, they show where typing starts before it does.
 */
@Composable
fun CodeBoxes(
    entry: CodeEntry,
    onChange: (CodeEntry) -> Unit,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
    alone: Boolean = true,
) {
    val label = stringResource(R.string.pair_code_label)
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val toolbar = LocalTextToolbar.current
    @Suppress("DEPRECATION") // The replacement reads the clipboard in a coroutine, for no gain with plain text.
    val clipboard = LocalClipboardManager.current
    var bounds by remember { mutableStateOf(Rect.Zero) }
    var focused by remember { mutableStateOf(false) }

    fun change(next: CodeEntry) {
        toolbar.hide()
        onChange(next)
    }

    FromTheLeft {
        BasicTextField(
            value = entry.toFieldValue(),
            onValueChange = { field ->
                if (field.text != entry.text) change(entry.edit(field.text, field.selection.end))
            },
            modifier = modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .onFocusChanged {
                    focused = it.isFocused
                    if (!it.isFocused) toolbar.hide()
                }
                .onGloballyPositioned { bounds = it.boundsInRoot() }
                .semantics { contentDescription = label },
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Characters,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Ascii,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { if (entry.isComplete) onDone() else keyboard?.hide() }),
            decorationBox = { field ->
                Box {
                    // The field itself stays out of sight: the boxes show its text.
                    Box(Modifier.matchParentSize().alpha(0f)) { field() }
                    val choose by rememberUpdatedState { box: Int ->
                        focus.requestFocus()
                        keyboard?.show()
                        change(entry.choose(box))
                    }
                    Row(
                        // Between two boxes the nearest one is meant.
                        Modifier.clearAndSetSemantics {}.pointerInput(Unit) {
                            detectTapGestures { choose(boxAt(it.x, size.width)) }
                        },
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        repeat(CodeEntry.LENGTH) { box ->
                            CodeBox(
                                character = entry.text.getOrNull(box),
                                active = entry.activeBox == box && (focused || alone),
                                onClick = { choose(box) },
                                onLongClick = {
                                    focus.requestFocus()
                                    toolbar.showMenu(
                                        rect = bounds,
                                        onPasteRequested = {
                                            clipboard.getText()?.let { change(entry.paste(it.text)) }
                                            toolbar.hide()
                                        },
                                    )
                                },
                            )
                        }
                    }
                }
            },
        )
    }
}

/** The box at [x] of a row that is [width] wide, or the nearest one. */
internal fun boxAt(x: Float, width: Int): Int = (x / width * CodeEntry.LENGTH).toInt().coerceIn(0, CodeEntry.LENGTH - 1)

/** A code is read from the left, whatever the language of the phone. */
@Composable
private fun FromTheLeft(content: @Composable () -> Unit) =
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr, content = content)

/** The code as it was sent, in boxes that take nothing any more. The headline says what happens with it. */
@Composable
fun SentCode(code: String, modifier: Modifier = Modifier) = FromTheLeft {
    Row(modifier.alpha(0.6f).clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        repeat(CodeEntry.LENGTH) { CodeBox(code.getOrNull(it), active = false) }
    }
}

/** The pages draw the boxes of the code with corners of 14 dp, between those of a key and of a field. */
private val BoxShape = RoundedCornerShape(14.dp)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RowScope.CodeBox(
    character: Char?,
    active: Boolean,
    onClick: (() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
) {
    val colors = Nyx.colors
    Box(
        Modifier
            .weight(1f)
            .heightIn(min = 60.dp)
            .clip(BoxShape)
            .background(colors.card)
            .border(if (active) 2.dp else 1.dp, if (active) colors.accent else colors.line, BoxShape)
            .then(
                if (onClick != null) Modifier.combinedClickable(onLongClick = onLongClick, onClick = onClick) else Modifier,
            ),
        contentAlignment = Alignment.Center,
    ) {
        if (character != null) Text(character.toString(), style = NyxType.code, color = colors.ink)
    }
}
