package dev.nyx.android.look

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.CappedFontScale
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyCap
import dev.nyx.android.design.KeyLine
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RoundButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.Typing
import dev.nyx.android.design.described
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.design.typedInto
import dev.nyx.android.diff.joined
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookKey
import dev.nyx.android.link.LookWay
import dev.nyx.android.voice.VoiceSheet

/** What is written for the page, and whether the person is at it. It is the same line however the phone is turned. */
@Stable
class TypeLine(val typing: Typing, text: MutableState<String>) {
    var text by text

    /** Before what was typed since. */
    fun takeBack(untyped: String) {
        text = if (text.isEmpty()) untyped else joined(untyped, text)
    }
}

@Composable
fun rememberTypeLine(): TypeLine {
    val typing = rememberTyping()
    val text = rememberSaveable { mutableStateOf("") }
    return remember(typing, text) { TypeLine(typing, text) }
}

/** Under a page: where it goes, a line to type into it, and the keys a page needs that a phone lacks. */
@Composable
fun PageKeys(
    enabled: Boolean,
    onAct: (LookAct) -> Unit,
    line: TypeLine,
    modifier: Modifier = Modifier,
    ways: Boolean = true,
    keys: Boolean = true,
) =
    Column(modifier.fillMaxWidth().background(Nyx.colors.background)) {
        Divider()
        Column(Modifier.padding(horizontal = Space.s8, vertical = Space.s8), Arrangement.spacedBy(Space.s8)) {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s4), verticalAlignment = Alignment.CenterVertically) {
                if (ways) PageWays(enabled, onAct)
                TypeInto(enabled, onAct, line, Modifier.weight(1f))
            }
            if (keys) CappedFontScale {
                KeyLine {
                    for ((key, label, spoken) in Keys) {
                        KeyCap(
                            Modifier.weight(1f),
                            Modifier
                                .clickable(enabled = enabled, role = Role.Button) { onAct(LookAct.Press(key)) }
                                .described(stringResource(spoken)),
                        ) { color -> Text(label, style = NyxType.key, color = if (enabled) color else Nyx.colors.muted, maxLines = 1) }
                    }
                }
            }
        }
    }

/** Back, forward and once more. */
@Composable
fun PageWays(enabled: Boolean, onAct: (LookAct) -> Unit) {
    val color = if (enabled) Nyx.colors.ink else Nyx.colors.muted
    RoundButton(Glyphs.PageBack, stringResource(R.string.look_page_back), { onAct(LookAct.Go(LookWay.Back)) }, color = color, enabled = enabled)
    RoundButton(Glyphs.PageForward, stringResource(R.string.look_page_forward), { onAct(LookAct.Go(LookWay.Forward)) }, color = color, enabled = enabled)
    RoundButton(Glyphs.Refresh, stringResource(R.string.look_page_reload), { onAct(LookAct.Go(LookWay.Reload)) }, color = color, enabled = enabled)
}

/** What is typed goes to the page as a whole, into what was tapped there. The keyboard goes with it: the next field is
 * tapped on the page, which it would hide. */
@Composable
private fun TypeInto(enabled: Boolean, onAct: (LookAct) -> Unit, line: TypeLine, modifier: Modifier) {
    val typing = line.typing
    var speaking by remember { mutableStateOf(false) }
    if (speaking) VoiceSheet({ line.text = joined(line.text, it) }, { speaking = false })
    val ready = enabled && line.text.isNotEmpty()
    fun send() {
        if (!ready) return
        typing.putAway()
        onAct(LookAct.Text(line.text))
        line.text = ""
    }
    Row(modifier.restsHere(typing), Arrangement.spacedBy(Space.s4), Alignment.CenterVertically) {
        NyxField(
            line.text,
            { line.text = it },
            stringResource(R.string.look_type_label),
            stringResource(R.string.look_type),
            Modifier.weight(1f).typedInto(typing, enabled),
            height = 48.dp,
            enabled = enabled,
            // An address, as in prose some keyboards put a space after each full stop.
            options = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Send),
            actions = KeyboardActions(onSend = { send() }),
        )
        RoundButton(
            Glyphs.Microphone,
            stringResource(R.string.speak),
            { typing.putAway(); speaking = true },
            color = Nyx.colors.muted,
            enabled = enabled,
        )
        RoundButton(
            Glyphs.Send,
            stringResource(R.string.look_type_send),
            ::send,
            fill = if (ready) Nyx.colors.accent else Nyx.colors.sunken,
            color = if (ready) Nyx.colors.onAccent else Nyx.colors.muted,
            enabled = ready,
        )
    }
}

private val Keys = listOf(
    Triple(LookKey.Tab, "Tab", R.string.key_tab),
    Triple(LookKey.Esc, "Esc", R.string.key_esc),
    Triple(LookKey.Up, "↑", R.string.key_up),
    Triple(LookKey.Down, "↓", R.string.key_down),
    Triple(LookKey.Backspace, "⌫", R.string.look_key_backspace),
    Triple(LookKey.Enter, "Enter", R.string.look_key_enter),
)
