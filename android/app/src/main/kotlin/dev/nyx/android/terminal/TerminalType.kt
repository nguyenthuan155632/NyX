package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** The text styles of the terminal screens that the rest of the app does not have. */
object TerminalType {
    @OptIn(ExperimentalTextApi::class)
    private val MediumMono = FontFamily(
        Font(
            R.font.jetbrains_mono,
            FontWeight.Medium,
            variationSettings = FontVariation.Settings(FontVariation.weight(500)),
        ),
    )

    val key = NyxType.smallMedium.copy(fontSize = 14.5.sp)
    val symbolKey = key.copy(fontFamily = MediumMono)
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

/** Behind something that is wrong or that deletes: the soft form of the colour for bad news. */
val softBad: Color
    @Composable @ReadOnlyComposable
    get() = if (Nyx.colors.isDark) Color(0xFF472824) else Color(0xFFF6DEDA)

/** The short bar under a key that is locked. */
fun Modifier.lockMark(color: Color): Modifier = size(14.dp, 2.dp).background(color, CircleShape)
