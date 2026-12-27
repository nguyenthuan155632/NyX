package dev.nyx.android.design.gallery

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Banner
import dev.nyx.android.design.CountBadge
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.SplitPicture
import dev.nyx.android.design.SplitSize
import dev.nyx.android.design.Status
import dev.nyx.android.design.StatusChip
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.terminal.PaneStrip
import dev.nyx.android.terminal.TerminalPlace

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun StatusGallery() = BoardPart {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        StatusChip(Status.Idle, "Idle")
        StatusChip(Status.Running, "Command running")
        StatusChip(Status.Working, "Agent working")
        StatusChip(Status.Waiting, "Waiting for you")
        StatusChip(Status.Finished, "Finished")
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TagGallery() = BoardPart {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Tag("High", Tone.Problem)
        Tag("Medium", Tone.Working)
        Tag("Low", Tone.Running)
        Tag("Open", Tone.Neutral)
        Tag("Repaired", Tone.Finished)
        Tag("Stale", Tone.Quiet)
        Tag("Repairing", Tone.Working)
    }
}

@Composable
internal fun BannerGallery() = BoardPart {
    Banner("Mac offline. This is how it was at 14:32.", Glyphs.Offline, Tone.Problem, action = "Retry")
    Banner("These lines changed after the review.", Glyphs.QuestionThin, Tone.Working)
}

private val ThreePanes = Layout.Split(true, 0.5f, Layout.Leaf(1), Layout.Split(false, 0.5f, Layout.Leaf(2), Layout.Leaf(3)))
private val TwoPanes = Layout.Split(true, 0.5f, Layout.Leaf(4), Layout.Leaf(5))
private val Statuses =
    mapOf(1L to Status.Waiting, 2L to Status.Running, 3L to Status.Idle, 4L to Status.Working, 5L to Status.Finished)

@Composable
internal fun PaneGallery() = BoardPart {
    Box(Modifier.clip(FieldShape).border(1.dp, Nyx.colors.line, FieldShape).padding(1.dp)) {
        val panes = listOf(
            Pane(1, "claude", Pane.Kind.Agent, Pane.State.Waiting),
            Pane(2, "dev server", Pane.Kind.Command, Pane.State.Running),
            Pane(3, "shell", Pane.Kind.Shell, Pane.State.Idle),
        )
        val tab = Tab(1, "api-server", folder = null, branch = null, ThreePanes, panes)
        PaneStrip(TerminalPlace(1, tab, 1), onPane = {}, onAll = {})
    }
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        SplitPicture(ThreePanes, Statuses::get, size = SplitSize.Large, selected = 1)
        SplitPicture(TwoPanes, Statuses::get, size = SplitSize.Large, selected = 5)
    }
}

/** Not on the board, which has no failed pane, and the number on a destination. */
@Composable
internal fun MoreStatusGallery() = BoardPart {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        StatusChip(Status.Failed, "Failed")
        CountBadge(1)
        CountBadge(12)
    }
}

@BoardPreview @Composable private fun Statuses() = Board { StatusGallery() }

@BoardPreview @Composable private fun Tags() = Board { TagGallery() }

@BoardPreview @Composable private fun Banners() = Board { BannerGallery() }

@BoardPreview @Composable private fun Panes() = Board { PaneGallery() }

@BoardPreview @Composable private fun MoreStatuses() = Board { MoreStatusGallery() }
