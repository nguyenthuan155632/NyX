package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

enum class AnswerLook { Main, Outlined, Quiet, Risky }

/** A button in the sizes of the agent view, from the 60 dp of an answer to the 48 dp of a quiet one. */
@Composable
fun AgentButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    look: AnswerLook = AnswerLook.Main,
    height: Dp = 60.dp,
    style: TextStyle = AgentType.bigButton,
    glyph: Glyph? = null,
    enabled: Boolean = true,
) {
    val colors = Nyx.colors
    val (fill, ink) = when {
        !enabled -> (if (look == AnswerLook.Quiet) Color.Transparent else colors.sunken) to colors.muted
        look == AnswerLook.Main -> colors.accent to colors.onAccent
        look == AnswerLook.Outlined -> Color.Transparent to colors.ink
        look == AnswerLook.Quiet -> Color.Transparent to colors.onTint
        else -> colors.bad to colors.background
    }
    val edge = if (enabled && look == AnswerLook.Outlined) colors.muted else Color.Transparent
    val shape = RoundedCornerShape(height / 2)
    Row(
        modifier
            .heightIn(min = height)
            .clip(shape)
            .background(fill)
            .border(1.dp, edge, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null && enabled) GlyphIcon(glyph, 20.dp, ink)
        Text(text, style = style, color = ink, textAlign = TextAlign.Center)
    }
}

/** "Reply with something else" and its like: words only, with the height of a button. */
@Composable
fun QuietAnswer(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) =
    AgentButton(text, onClick, modifier, AnswerLook.Quiet, 48.dp, NyxType.button, enabled = enabled)
