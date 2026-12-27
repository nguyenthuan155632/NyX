package dev.nyx.android.debug

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import dev.nyx.android.BuildConfig
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeLink

private val LocalOpenDebugMenu = staticCompositionLocalOf<(() -> Unit)?> { null }

/** A long press here opens the debug menu. Does nothing in a release build or with a real link. */
@Composable
fun Modifier.debugMenuGesture(): Modifier {
    val open = LocalOpenDebugMenu.current ?: return this
    return pointerInput(open) { detectTapGestures(onLongPress = { open() }) }
}

/** Lets [content] open a menu that jumps to any state of the [FakeLink], and of the [findings] when they are fake too. */
@Composable
fun DebugMenuHost(link: NyxLink, findings: FindingsLink, content: @Composable () -> Unit) {
    if (!BuildConfig.DEBUG || link !is FakeLink) return content()

    var open by remember { mutableStateOf(false) }
    CompositionLocalProvider(LocalOpenDebugMenu provides { open = true }, content = content)
    if (open) {
        NyxSheet(onDismiss = { open = false }) { close ->
            Text("Show a state", style = NyxType.question)
            Column {
                for (scene in FakeLink.Scene.entries) SceneRow(scene.label) { close { link.show(scene) } }
                if (findings is FakeFindingsLink) {
                    for (scene in FakeFindingsLink.Scene.entries) SceneRow(scene.label) { close { findings.show(scene) } }
                }
            }
        }
    }
}

@Composable
private fun SceneRow(label: String, onClick: () -> Unit) = Box(
    Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = onClick),
    contentAlignment = Alignment.CenterStart,
) { Text(label, style = NyxType.note) }
