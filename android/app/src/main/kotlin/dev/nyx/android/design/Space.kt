package dev.nyx.android.design

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp

/** The steps of the spacing scale, named by their size, and what the common distances are. */
object Space {
    val s4 = 4.dp
    val s8 = 8.dp
    val s12 = 12.dp
    val s16 = 16.dp
    val s20 = 20.dp
    val s24 = 24.dp
    val s32 = 32.dp
    val s48 = 48.dp

    /** From the edge of the screen to a card. */
    val side = s16
    val betweenCards = s12
    val insideCard = s16
    val insideCardSide = 18.dp

    /** The least height and width of anything that can be tapped, with the room around it. */
    val touch = s48
}

/** The corner radii, named by what has them. */
object Corners {
    val tag = 8.dp
    val key = 12.dp
    val field = 16.dp
    val card = 20.dp
    val question = 24.dp
    val sheet = 28.dp
}

val TagShape = RoundedCornerShape(Corners.tag)
val KeyShape = RoundedCornerShape(Corners.key)
val FieldShape = RoundedCornerShape(Corners.field)
val CardShape = RoundedCornerShape(Corners.card)
val QuestionShape = RoundedCornerShape(Corners.question)
val SheetShape = RoundedCornerShape(topStart = Corners.sheet, topEnd = Corners.sheet)
