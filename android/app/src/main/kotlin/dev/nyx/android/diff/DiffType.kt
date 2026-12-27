package dev.nyx.android.diff

import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.NyxType

private fun TextStyle.at(size: Float, line: Float, weight: FontWeight? = null) =
    copy(fontSize = size.sp, lineHeight = line.sp, fontWeight = weight ?: fontWeight)

/** The sizes of type that only these screens have, made from the families of [NyxType]. */
object DiffType {
    /** Every letter as it is in the file: the font would draw some pairs, such as !=, as one sign. */
    val code = NyxType.path.at(13f, 21f).copy(fontFeatureSettings = "'calt' 0")
    val codeLarge = code.at(14f, 23f)
    val lineNumber = NyxType.path.at(12f, 21f)
    val counts = NyxType.path.copy(fontWeight = FontWeight.SemiBold)
    val folder = NyxType.path.at(12f, 18f)
    val branch = NyxType.path.at(13f, 20f)
    val letter = NyxType.path.at(13f, 20f, FontWeight.SemiBold)
    val printed = NyxType.path.at(12.5f, 20f)

    val sheetTitle = NyxType.title.at(28f, 32f)
    val findingTitle = NyxType.question.at(23f, 27f)

    val fileName = NyxType.rowText.at(15.5f, 21f, FontWeight.Medium)
    val rowTitle = NyxType.rowText.at(16f, 22f, FontWeight.Medium)
    val groupTitle = NyxType.rowText.at(16f, 22f, FontWeight.SemiBold)
    val count = NyxType.rowText.at(15f, 21f)
    val finding = NyxType.rowText.at(15.5f, 23f)
    val explanation = NyxType.rowText.at(16f, 24f)
    val banner = NyxType.small.at(14f, 19f, FontWeight.Medium)
    val chip = NyxType.badge.at(12.5f, 16f)

    val buttonSmall = NyxType.button.at(15f, 18f)
    val buttonLarge = NyxType.button.at(17f, 20f)
}
