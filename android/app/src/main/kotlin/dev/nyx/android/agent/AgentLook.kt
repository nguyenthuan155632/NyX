package dev.nyx.android.agent

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.design.Glyph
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

object AgentGlyphs {
    val Chat = Glyph(24f, 1.7f) { line("M4 5.5 h16 v11 h-9 L6.5 20 v-3.5 H4 z") }
    val Terminal = Glyph(24f, 1.7f) { line("M5 7 l5 5 l-5 5 M12.5 18 H19") }

    val Read = Glyph(24f, 1.7f) {
        line("M2.5 12 S6 5.5 12 5.5 S21.5 12 21.5 12 S18 18.5 12 18.5 S2.5 12 2.5 12 z")
        circle(12f, 12f, 2.8f)
    }
    val Edit = Glyph(24f, 1.7f) { line("M5 19 l1 -4 L16 5 l3 3 L9 18 z") }

    /** These two are not in the design, which shows only the steps above. */
    val Search = Glyph(24f, 1.7f) {
        circle(10.5f, 10.5f, 6f)
        line("M15 15 l5 5")
    }
    val Other = Glyph(24f, 1.7f) { line("M6 12 h0.01 M12 12 h0.01 M18 12 h0.01") }

    val Open = Glyph(24f, 1.7f) { line("M9 5.5 l6.5 6.5 L9 18.5") }
    val Down = Glyph(24f, 1.7f) { line("M12 5 v14 M6 13 l6 6 l6 -6") }
    val Send = Glyph(24f, 1.7f) { line("M12 19 V5 M6 11 l6 -6 l6 6") }
    val Speak = Glyph(24f, 1.7f) {
        box(9f, 3.5f, 6f, 11f, 3f)
        line("M5.5 11.5 a6.5 6.5 0 0 0 13 0 M12 18 v3")
    }
    val Folder = Glyph(24f, 1.7f) { line("M3.5 6.5 h6 l2 2.5 h9 v9.5 h-17 z") }

    val Yes = Glyph(24f, 1.7f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val No = Glyph(24f, 1.7f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }
    val Offline = Glyph(24f, 1.7f) {
        line("M4 4 l16 16 M8.5 14.5 a5 5 0 0 1 6 -0.6 M5 11 a10 10 0 0 1 3 -2 M19 11 a10 10 0 0 0 -7 -2.8 M12 18.5 h0.01")
    }
    val Risk = Glyph(24f, 1.7f) { line("M12 4 L21 19.5 H3 z M12 10 v4.5 M12 17 h0.01") }
}

/** The widest the words of a conversation run. */
val ReadingWidth = 720.dp

/** The widest a stack of large buttons gets. */
val AnswerWidth = 560.dp
