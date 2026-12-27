package dev.nyx.android.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.graphics.Color

/** What a coloured part of the screen means: the fill of a chip, a tag, a banner, and what is written on it. */
enum class Tone {
    /** Nothing to worry about: an open finding. */
    Neutral,

    /** Out of the way: a stale finding, an idle pane. */
    Quiet,
    Accent,
    Finished,
    Running,
    Working,
    Problem,

    /** The worst there is, on the full colour instead of the soft one. */
    Grave;

    /** The soft colour behind. */
    val fill: Color
        @Composable @ReadOnlyComposable get() = Nyx.colors.let {
            when (this) {
                Neutral, Quiet -> it.sunken
                Accent -> it.accentSoft
                Finished -> it.finishedSoft
                Running -> it.runningSoft
                Working -> it.workingSoft
                Problem -> it.problemSoft
                Grave -> it.problem
            }
        }

    /** The strong colour of text and icons on [fill]. */
    val content: Color
        @Composable @ReadOnlyComposable get() = Nyx.colors.let {
            when (this) {
                Neutral -> it.ink
                Quiet -> it.muted
                Accent -> it.onAccentSoft
                Finished -> it.finished
                Running -> it.running
                Working -> it.working
                Problem -> it.problem
                Grave -> it.background
            }
        }
}
