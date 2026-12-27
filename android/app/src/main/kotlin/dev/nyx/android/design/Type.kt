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
import androidx.compose.ui.text.style.TextMotion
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
    variable(R.font.jetbrains_mono, FontWeight.Medium),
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

/** The type scale. The names of the board are at the end; most of them are styles the screens use by another name. */
@Immutable
object NyxType {
    val welcome = serif(38f, 44f)
    val headline = serif(34f, 39f)
    val title = serif(30f, 35f)
    /** The headline of a phone on its side. */
    val headlineLow = serif(27f, 31f)
    /** What an empty, failed or waiting screen says in its middle. */
    val stateTitle = serif(28f, 32f)
    val question = serif(25f, 29f)
    /** Beside the back arrow of a screen opened from another. */
    val barTitle = serif(22f, 26f)
    val wordmark = serif(23f, 28f, FontWeight.Medium).copy(letterSpacing = 0.em)
    val wordmarkLarge = serif(31f, 36f, FontWeight.Medium).copy(letterSpacing = 0.em)

    val lead = text(17f, 25f)
    val message = text(16.5f, 25f)
    val note = text(16f, 23f)
    val hint = text(16f, 22f)
    val button = text(16f, 20f, FontWeight.SemiBold)
    val buttonLarge = text(17f, 22f, FontWeight.SemiBold)
    val buttonSmall = text(15f, 20f, FontWeight.SemiBold)
    val stateText = text(16f, 24f)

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

    val listTitle = text(16f, 22f, FontWeight.Medium)
    val listNote = text(14f, 19f)
    val banner = text(14f, 19f, FontWeight.Medium)
    val bannerAction = text(14f, 19f, FontWeight.SemiBold)
    val step = text(14.5f, 20f, FontWeight.Medium)
    val status = text(15f, 21f)
    val statusStrong = text(15f, 21f, FontWeight.SemiBold)
    val chip = text(13f, 18f, FontWeight.SemiBold)
    val tag = text(12.5f, 16f, FontWeight.SemiBold)
    val key = text(14.5f, 20f, FontWeight.Medium)
    val keySign = text(14.5f, 20f, FontWeight.Medium, JetBrainsMono)

    val path = text(12.5f, 19f, family = JetBrainsMono)
    val code = text(24f, 32f, FontWeight.SemiBold, JetBrainsMono)
    val count = text(12.5f, 19f, FontWeight.SemiBold, JetBrainsMono)
    val diffNumber = text(12f, 21f, family = JetBrainsMono)
    val diffSign = text(13f, 21f, FontWeight.SemiBold, JetBrainsMono)

    // The names on the board.
    val screenTitle = headline
    val sheetTitle = question
    val agentMessage = message
    val body = note
    val quiet = listNote
    val tabLabel = tag

    /** The size a terminal starts with. Pinching takes it from [TERMINAL_MIN] to [TERMINAL_MAX]. */
    val terminal = path
    /** The letters keep their exact width instead of a whole number of pixels, so lines are as long as designed. */
    val diff = text(13f, 21f, family = JetBrainsMono).copy(textMotion = TextMotion.Animated)

    const val TERMINAL_MIN = 9f
    const val TERMINAL_MAX = 20f
}
