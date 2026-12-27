package dev.nyx.android.agent.debug

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import dev.nyx.android.BuildConfig
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.fake.FakeAgentSession

/**
 * Lets a long press on the name of the agent jump to any part of the [FakeAgentSession]. [content] gets the
 * modifier that listens for it, which does nothing in a build without sample content or with a real link.
 */
@Composable
fun AgentDebugMenu(session: AgentSession, content: @Composable (gesture: Modifier) -> Unit) {
    if (!BuildConfig.SAMPLES || session !is FakeAgentSession) return content(Modifier)

    var open by remember { mutableStateOf(false) }
    content(Modifier.pointerInput(Unit) { detectTapGestures(onLongPress = { open = true }) })
    if (open) {
        NyxSheet(onDismiss = { open = false }) { close ->
            Text("Show a state", style = NyxType.question)
            Column {
                for (scene in FakeAgentSession.Scene.entries) {
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .clickable { close { session.show(scene) } },
                        contentAlignment = Alignment.CenterStart,
                    ) { Text(scene.label, style = NyxType.note) }
                }
            }
        }
    }
}
