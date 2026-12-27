package dev.nyx.android.design

import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.nyx.android.R

@OptIn(ExperimentalTextApi::class)
private fun variable(resource: Int, weight: FontWeight, vararg axes: FontVariation.Setting) = Font(
    resId = resource,
    weight = weight,
    variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight), *axes),
)

private val Figtree = FontFamily(
    variable(R.font.figtree, FontWeight.Normal),
    variable(R.font.figtree, FontWeight.Medium),
    variable(R.font.figtree, FontWeight.SemiBold),
)

private val JetBrainsMono = FontFamily(
    variable(R.font.jetbrains_mono, FontWeight.Normal),
    variable(R.font.jetbrains_mono, FontWeight.SemiBold),
)

/** Newsreader draws finer letters the larger it is set. Its optical size axis has to be told the size. */
private fun newsreader(size: Float, weight: FontWeight) =
    FontFamily(variable(R.font.newsreader, weight, FontVariation.Setting("opsz", size)))

/** Splits the leading evenly above and below the letters, on the first and last line too. */
private val EvenLines = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

private fun text(
    size: Float,
    line: Float,
    weight: FontWeight = FontWeight.Normal,
    family: FontFamily = Figtree,
) = TextStyle(
    fontFamily = family,
    fontWeight = weight,
    fontSize = size.sp,
    lineHeight = line.sp,
    lineHeightStyle = EvenLines,
    platformStyle = PlatformTextStyle(includeFontPadding = false),
)

private fun serif(size: Float, line: Float, weight: FontWeight = FontWeight.Normal) =
    text(size, line, weight, newsreader(size, weight))
        .copy(letterSpacing = (-0.01).em, lineBreak = LineBreak.Heading)

@Immutable
object NyxType {
    val welcome = serif(38f, 44f)
    val headline = serif(34f, 39f)
    val title = serif(30f, 35f)
    val question = serif(25f, 29f)
    val wordmark = serif(23f, 28f, FontWeight.Medium).copy(letterSpacing = 0.em)

    val lead = text(17f, 25f)
    val message = text(16.5f, 25f)
    val note = text(16f, 23f)
    val hint = text(16f, 22f)
    val button = text(16f, 20f, FontWeight.SemiBold)

    val cardTitle = text(17f, 22f, FontWeight.SemiBold)
    val rowTitle = text(15.5f, 22f, FontWeight.SemiBold)
    val rowText = text(14.5f, 20f)
    val label = text(14.5f, 20f, FontWeight.SemiBold)
    val paneName = text(15f, 20f, FontWeight.Medium)
    val small = text(14f, 20f)
    val smallMedium = text(14f, 20f, FontWeight.Medium)
    val smallStrong = text(14f, 20f, FontWeight.SemiBold)

    val destination = text(12.5f, 16f, FontWeight.Medium)
    val destinationSelected = text(12.5f, 16f, FontWeight.SemiBold)
    val badge = text(12f, 14f, FontWeight.SemiBold)

    val path = text(12.5f, 19f, family = JetBrainsMono)
    val code = text(24f, 32f, FontWeight.SemiBold, JetBrainsMono)
}
