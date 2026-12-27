package dev.nyx.android.home

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.Dp
import dev.nyx.android.design.Status
import dev.nyx.android.design.StatusIcon
import dev.nyx.android.link.Pane.State

/** How the design shows each state of a pane. */
val State.status: Status
    get() = when (this) {
        State.Idle -> Status.Idle
        State.Running -> Status.Running
        State.Working -> Status.Working
        State.Waiting -> Status.Waiting
        State.Finished -> Status.Finished
        State.Failed -> Status.Failed
    }

/** The state of a pane as an icon. The words beside it say the same, so it is decoration. */
@Composable
fun StateIcon(state: State, size: Dp) = StatusIcon(state.status, size)
