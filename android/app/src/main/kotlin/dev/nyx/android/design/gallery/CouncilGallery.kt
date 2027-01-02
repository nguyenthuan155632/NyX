package dev.nyx.android.design.gallery

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.HoldButton
import dev.nyx.android.design.HoldWords
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Position
import dev.nyx.android.design.PositionPair
import dev.nyx.android.design.Thread
import dev.nyx.android.design.ThreadKnot
import dev.nyx.android.design.ThreadRail

/** Not on the boards: how two agents stand to each point of a plan. */
@Composable
internal fun ThreadGallery() = BoardPart {
    Column {
        for (thread in Thread.entries) {
            Row(Modifier.height(IntrinsicSize.Min).heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
                ThreadRail(ThreadKnot(thread, thread.ordinal == 0, thread == Thread.entries.last()))
                Text(thread.name, style = NyxType.listNote)
            }
        }
    }
}

@Composable
internal fun DecisionGallery() = BoardPart {
    PositionPair(
        listOf(
            Position("Claude Code", "Each keystroke as an operation", Nyx.colors.seatA, listOf("Would change if merging takes more than 5 ms")),
            Position("Codex", "The whole text, with a count", Nyx.colors.seatB, listOf("Would change if an edit is lost with it")),
        ),
    )
    val words = HoldWords("Hold to approve", "Approve", "Confirm")
    HoldButton(1, words, {})
    HoldButton(2, words, {}, enabled = false, why = "The Mac is not connected.")
}

@BoardPreview @Composable private fun Threads() = Board { ThreadGallery() }

@BoardPreview @Composable private fun Decisions() = Board { DecisionGallery() }
