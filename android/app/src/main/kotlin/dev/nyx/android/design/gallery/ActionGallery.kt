package dev.nyx.android.design.gallery

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyCap
import dev.nyx.android.design.KeyLine
import dev.nyx.android.design.KeyPad
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxField
import dev.nyx.android.design.NyxSwitch
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.design.SegmentedControl

@Composable
private fun Line(content: @Composable RowScope.() -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(10.dp), content = content)

@Composable
internal fun ButtonGallery() = BoardPart {
    Line {
        NyxButton("Approve once", {}, Modifier.weight(1f), glyph = Glyphs.Yes, size = ButtonSize.Answer)
        NyxButton("Deny", {}, Modifier.weight(1f), ButtonLook.Outlined, glyph = Glyphs.No, size = ButtonSize.Answer)
    }
    Line {
        NyxButton("Scan", {}, Modifier.weight(1f), ButtonLook.Tinted, glyph = Glyphs.Scan)
        NyxButton("Split", {}, Modifier.weight(1f), ButtonLook.Neutral)
        NyxButton("Off", {}, Modifier.weight(1f), enabled = false)
    }
    Line {
        NyxButton("Unpair", {}, Modifier.weight(1f), ButtonLook.Danger)
        NyxButton("Text button", {}, Modifier.weight(1f), ButtonLook.Text)
    }
}

@Composable
internal fun KeyGallery() = BoardPart {
    Box(Modifier.clip(CardShape).border(1.dp, Nyx.colors.line, CardShape).padding(1.dp)) {
        KeyPad {
            KeyLine {
                for (name in listOf("Esc", "Tab", "Ctrl", "Alt")) {
                    KeyCap(name, name, {}, Modifier.weight(1f), held = name == "Ctrl")
                }
                KeyCap("↑", "Up", {}, Modifier.weight(1f), sign = true)
                KeyCap(Glyphs.Paste, "Paste", {}, Modifier.weight(1f))
                KeyCap(Glyphs.Microphone, "Speak", {}, Modifier.weight(1f))
            }
            KeyLine {
                for (sign in listOf("|", "/", "~", "←", "↓", "→", "-")) {
                    KeyCap(sign, sign, {}, Modifier.weight(1f), sign = true)
                }
            }
        }
    }
}

@Composable
internal fun ReplyGallery() = BoardPart {
    var text by remember { mutableStateOf("") }
    ReplyField(text, { text = it }, "Reply to claude", ReplyLabels("Reply", "Speak", "Send"), {}, onSpeak = {})
}

/** Beside what is on the board: the reply with text in it, a text field, and the choice of the settings. */
@Composable
internal fun InputGallery() = BoardPart {
    ReplyField("Yes, go on", {}, "Reply to claude", ReplyLabels("Reply", "Speak", "Send"), {}, onSpeak = {})
    NyxField("", {}, "Address", "macbook-pro")
    SegmentedControl(listOf("Dark", "Light", "Follow theme"), "Dark", {}) { it }
}

@Composable
internal fun SwitchGallery() = BoardPart {
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        NyxSwitch(true, {}, description = "On")
        NyxSwitch(false, {}, description = "Off")
    }
}

@BoardPreview @Composable private fun Buttons() = Board { ButtonGallery() }

@BoardPreview @Composable private fun Keys() = Board { KeyGallery() }

@BoardPreview @Composable private fun Inputs() = Board { InputGallery() }

@BoardPreview @Composable private fun Switches() = Board { SwitchGallery() }
