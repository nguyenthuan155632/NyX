package dev.nyx.android.council

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.design.seatBar
import dev.nyx.android.link.CouncilSeat
import dev.nyx.android.link.CouncilTask
import dev.nyx.android.link.CouncilView

/** The colour of a seat. There are two, and what is of neither is quiet. */
@Composable
@ReadOnlyComposable
internal fun seatColor(seat: String?): Color = when (seat) {
    "a" -> Nyx.colors.seatA
    "b" -> Nyx.colors.seatB
    else -> Nyx.colors.muted
}

/** The same by the name that stands beside what it said. */
@Composable
@ReadOnlyComposable
internal fun CouncilView.colorOf(name: String): Color = seatColor(seats.find { it.name == name }?.id)

@Composable
internal fun SeatsCard(view: CouncilView, modifier: Modifier = Modifier) = Column(modifier, Arrangement.spacedBy(6.dp)) {
    SectionTitle(stringResource(R.string.council_seats))
    NyxCard(Modifier.fillMaxWidth(), spacing = 14.dp) { view.seats.forEach { Seat(it, view.tasks.find { task -> task.id == it.task }) } }
}

@Composable
private fun Seat(seat: CouncilSeat, task: CouncilTask?) = Column(Modifier.fillMaxWidth().seatBar(seatColor(seat.id)), Arrangement.spacedBy(2.dp)) {
    Text(seat.name, style = NyxType.label, color = seatColor(seat.id))
    val does = when {
        seat.isGone -> stringResource(R.string.council_seat_gone)
        seat.state == "invited" -> stringResource(R.string.council_seat_invited)
        else -> task?.title ?: seat.does ?: stringResource(R.string.council_seat_present)
    }
    Text(does, style = NyxType.listNote)
    if (!seat.isGone && task != null && !seat.does.isNullOrBlank()) Text(seat.does, style = NyxType.small, color = Nyx.colors.muted)
}

/** What is to be built, with who has it. */
@Composable
internal fun TasksCard(view: CouncilView, modifier: Modifier = Modifier) = Column(modifier, Arrangement.spacedBy(6.dp)) {
    SectionTitle(stringResource(R.string.council_tasks))
    ListCard {
        view.tasks.forEachIndexed { at, task ->
            if (at > 0) RowDivider()
            ListRow(task.title, note = view.seat(task.owner)?.name ?: stringResource(R.string.council_nobody)) { Tag(stringResource(task.word()), task.tone()) }
        }
    }
}

private fun CouncilTask.word(): Int = when {
    state == "done" || state == "joined" -> R.string.council_task_done
    state == "dropped" -> R.string.council_task_dropped
    held -> R.string.council_task_held
    state == "running" -> R.string.council_task_running
    state == "ready" -> R.string.council_task_ready
    else -> R.string.council_task_open
}

private fun CouncilTask.tone(): Tone = when {
    state == "done" || state == "joined" -> Tone.Finished
    state == "dropped" -> Tone.Quiet
    !held && state == "running" -> Tone.Working
    else -> Tone.Neutral
}

/** Other lines of thought. They have a page each that looks like this one. */
@Composable
internal fun BranchesCard(view: CouncilView, onOpen: (String?) -> Unit, modifier: Modifier = Modifier) = Column(modifier, Arrangement.spacedBy(6.dp)) {
    SectionTitle(stringResource(R.string.council_branches))
    ListCard {
        val others = view.branches.filter { it.id != view.branch }
        if (view.inBranch != null) ListRow(stringResource(R.string.council_main_branch), onClick = { onOpen(null) })
        others.forEachIndexed { at, branch ->
            if (at > 0 || view.inBranch != null) RowDivider()
            ListRow(branch.name.ifBlank { branch.id }, onClick = { onOpen(branch.id) })
        }
    }
}
