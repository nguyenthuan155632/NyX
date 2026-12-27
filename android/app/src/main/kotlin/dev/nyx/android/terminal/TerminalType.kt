package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.NyxType

/** The text styles of the terminal screens that the rest of the app does not have. */
object TerminalType {
    val chip = NyxType.smallMedium.copy(fontSize = 14.5.sp)
    val heldNote = NyxType.smallMedium
    val note = NyxType.small.copy(fontSize = 14.5.sp)
    val banner = NyxType.smallMedium.copy(lineHeight = 19.sp)
    val cardStatus = NyxType.smallMedium.copy(fontSize = 13.5.sp, lineHeight = 19.sp)
    val bubble = NyxType.label.copy(fontSize = 15.sp)
    val indicator = NyxType.button.copy(lineHeight = 22.sp)
    val sideTitle = NyxType.paneName.copy(fontWeight = FontWeight.SemiBold)
    val sideBranch = NyxType.path.copy(fontSize = 12.sp, lineHeight = 18.sp)
    val typed = NyxType.path.copy(fontSize = 13.5.sp, lineHeight = 21.sp)
    val typedLabel = NyxType.small.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val listening = NyxType.label.copy(fontSize = 15.sp, lineHeight = 21.sp)
}

/** The short bar under a key that is locked. */
fun Modifier.lockMark(color: Color): Modifier = size(14.dp, 2.dp).background(color, CircleShape)
