package dev.nyx.android.agent

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.NyxType

// What the agent view adds to the design package: text sizes and icons from its pages.

object AgentType {
    val statusQuiet = NyxType.small.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val status = NyxType.small.copy(fontSize = 13.5.sp, lineHeight = 18.sp)
    val statusStrong = status.copy(fontWeight = FontWeight.SemiBold)

    val stepTitle = NyxType.paneName.copy(fontSize = 14.5.sp)
    val count = NyxType.path.copy(fontWeight = FontWeight.SemiBold)
    val activity = NyxType.small.copy(fontSize = 15.sp, lineHeight = 21.sp)
    val strip = NyxType.label.copy(fontSize = 15.5.sp, lineHeight = 21.sp)
    val banner = NyxType.smallMedium.copy(lineHeight = 19.sp)
    val riskNote = NyxType.paneName.copy(fontSize = 14.5.sp)

    val command = NyxType.path.copy(fontSize = 14.sp, lineHeight = 22.sp)
    val inlineCode = NyxType.path.copy(fontSize = 14.5.sp)

    val bigButton = NyxType.button.copy(fontSize = 17.sp)
    val sectionTitle = NyxType.button.copy(lineHeight = 22.sp)
    val smallButton = NyxType.button.copy(fontSize = 15.sp)
    val option = NyxType.button.copy(fontSize = 16.5.sp, lineHeight = 22.sp)
    val optionNumber = NyxType.label.copy(fontSize = 15.sp, lineHeight = 21.sp)

    val lowQuestion = NyxType.question.copy(fontSize = 23.sp, lineHeight = 27.sp)
    val spoken = NyxType.question.copy(fontSize = 26.sp, lineHeight = 30.sp)
    val empty = NyxType.title.copy(fontSize = 28.sp, lineHeight = 32.sp)
    val emptyNote = NyxType.note.copy(lineHeight = 24.sp)
}

/** The widest the words of a conversation run. */
val ReadingWidth = 720.dp

/** The widest a stack of large buttons gets. */
val AnswerWidth = 560.dp
