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
import dev.nyx.android.link.CouncilLink
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.fake.FakeCouncilLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeUploadLink

private val LocalOpenDebugMenu = staticCompositionLocalOf<(() -> Unit)?> { null }

/** A long press here opens the debug menu. Does nothing in a build without sample content. */
@Composable
fun Modifier.debugMenuGesture(): Modifier {
    val open = LocalOpenDebugMenu.current ?: return this
    return pointerInput(open) { detectTapGestures(onLongPress = { open() }) }
}

/**
 * Lets [content] open a menu that swaps the Mac for sample content, and jumps to any state of the [sample] and
 * of its [findings], and lets the next of its [uploads] go wrong.
 */
@Composable
fun DebugMenuHost(
    sample: FakeLink?,
    findings: FindingsLink,
    uploads: UploadLink,
    council: CouncilLink,
    useSample: (Boolean) -> Unit,
    content: @Composable () -> Unit,
) {
    if (!BuildConfig.SAMPLES) return content()

    var open by remember { mutableStateOf(false) }
    CompositionLocalProvider(LocalOpenDebugMenu provides { open = true }, content = content)
    if (open) {
        NyxSheet(onDismiss = { open = false }) { close ->
            if (sample != null) {
                Text("Show a state", style = NyxType.question)
                Column {
                    for (scene in FakeLink.Scene.entries) Choice(scene.label) { close { sample.show(scene) } }
                    if (findings is FakeFindingsLink) {
                        for (scene in FakeFindingsLink.Scene.entries) Choice(scene.label) { close { findings.show(scene) } }
                    }
                    if (council is FakeCouncilLink) {
                        for (scene in FakeCouncilLink.Scene.entries) Choice(scene.label) { close { council.show(scene) } }
                    }
                    if (uploads is FakeUploadLink) {
                        for (hitch in FakeUploadLink.Hitch.entries) Choice(hitch.label) { close { uploads.next = hitch } }
                    }
                    Choice("Back to the real Mac") { close { useSample(false) } }
                }
            } else {
                Text("Debug", style = NyxType.question)
                Choice("Show sample content") { close { useSample(true) } }
            }
        }
    }
}

@Composable
private fun Choice(label: String, onClick: () -> Unit) = Box(
    Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClick = onClick),
    contentAlignment = Alignment.CenterStart,
) { Text(label, style = NyxType.note) }
