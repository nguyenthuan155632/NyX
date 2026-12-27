package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx

/** The right half of a wide screen: the terminal of the same pane under a title of its own. */
@Composable
internal fun TerminalBeside(titled: Boolean = true, terminal: @Composable () -> Unit) = Row(Modifier.width(452.dp).fillMaxHeight()) {
    Box(Modifier.width(1.dp).fillMaxHeight().background(Nyx.colors.line))
    Column(Modifier.weight(1f)) {
        if (titled) {
            Box(Modifier.heightIn(min = 60.dp).padding(horizontal = 18.dp), contentAlignment = Alignment.CenterStart) {
                Text(stringResource(R.string.agent_terminal), Modifier.semantics { heading() }, style = AgentType.sectionTitle)
            }
        }
        Box(Modifier.weight(1f)) { terminal() }
    }
}
