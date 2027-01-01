package dev.nyx.android.design

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp

/** The steps of the spacing scale, named by their size. */
object Space {
    val s4 = 4.dp
    val s8 = 8.dp
    val s12 = 12.dp
    val s16 = 16.dp
    val s20 = 20.dp
    val s24 = 24.dp
    val s32 = 32.dp
    val s48 = 48.dp

    /** The least height and width of anything that can be tapped, with the room around it. */
    val touch = s48

    /**
     * The least height of a quiet row in a conversation: the lines stand as close as those of a log, which is worth more there
     * than the height of a finger. All of the width can be tapped instead.
     */
    val quietRow = 30.dp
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
