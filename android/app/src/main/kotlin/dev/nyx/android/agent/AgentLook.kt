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

    /** What the agent runs with, as the third line of the bar: the bar gets no taller for it. */
    val info = NyxType.small.copy(fontSize = 12.5.sp, lineHeight = 17.sp)

    val activity = NyxType.small.copy(fontSize = 15.sp, lineHeight = 21.sp)
    val strip = NyxType.label.copy(fontSize = 15.5.sp, lineHeight = 21.sp)
    val riskNote = NyxType.paneName.copy(fontSize = 14.5.sp)

    val command = NyxType.path.copy(fontSize = 14.sp, lineHeight = 22.sp)
    val inlineCode = NyxType.path.copy(fontSize = 15.sp)

    /** What the agent and the person say. The three headings are those of an answer. */
    val reading = NyxType.lead
    val heading1 = NyxType.lead.copy(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold)
    val heading2 = NyxType.lead.copy(fontSize = 19.sp, lineHeight = 25.sp, fontWeight = FontWeight.SemiBold)
    val heading3 = NyxType.lead.copy(fontWeight = FontWeight.SemiBold)
    val table = NyxType.status
    val code = NyxType.diff
    val steps = NyxType.status

    val sectionTitle = NyxType.button.copy(lineHeight = 22.sp)
    val option = NyxType.button.copy(fontSize = 16.5.sp, lineHeight = 22.sp)
    val optionNumber = NyxType.label.copy(fontSize = 15.sp, lineHeight = 21.sp)

    val lowQuestion = NyxType.question.copy(fontSize = 23.sp, lineHeight = 27.sp)
    val spoken = NyxType.question.copy(fontSize = 26.sp, lineHeight = 30.sp)
}

/** The widest the words of a conversation run. */
val ReadingWidth = 720.dp

/** The widest a stack of large buttons gets. */
val AnswerWidth = 560.dp
