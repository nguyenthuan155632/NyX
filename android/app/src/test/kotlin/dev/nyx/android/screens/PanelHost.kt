package dev.nyx.android.screens

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.unit.Dp
import dev.nyx.android.findings.PageActions
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.robolectric.shadows.ShadowLooper
import java.util.TimeZone
import java.util.concurrent.TimeUnit

/** 14:32 in the time zone of the pictures. */
const val PANEL_NOW = 1_799_937_120L

/** The tablet of the design. */
const val WIDE_TABLET = "w1280dp-h800dp-land-xhdpi"

fun mainScope() = CoroutineScope(Dispatchers.Main)

/** The hour in the pictures is the same on every machine. */
fun holdTimeZone() = TimeZone.setDefault(TimeZone.getTimeZone("UTC"))

/** Lets a fake answer, and what is animated come to rest. */
fun ComposeContentTestRule.settle(millis: Long = 1_000) {
    ShadowLooper.idleMainLooper(millis, TimeUnit.MILLISECONDS)
    // Long enough each time for what a page asks for once it has the first answer.
    repeat(3) {
        // What a model changed outside of the composition. Compose hands that on by itself through the main thread of
        // the first test in the process, which is gone in the later ones.
        Snapshot.sendApplyNotifications()
        mainClock.advanceTimeBy(400)
        ShadowLooper.idleMainLooper(200, TimeUnit.MILLISECONDS)
    }
    mainClock.advanceTimeBy(400)
}

/** A page among the destinations, which it can hide. */
@Composable
fun PanelHost(destination: Destination, page: @Composable (bottom: Dp, actions: PageActions) -> Unit) {
    var filled by remember { mutableStateOf(false) }
    val actions = remember { PageActions(retry = {}, leave = {}, fillScreen = { filled = it }) }
    MainFrame(destination.takeUnless { filled }, waiting = 1, onSelect = {}) { page(it, actions) }
}
