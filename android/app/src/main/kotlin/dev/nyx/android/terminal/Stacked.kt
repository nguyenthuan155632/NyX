package dev.nyx.android.terminal

import dev.nyx.android.link.Layout

/** The most panes that stand above each other, for the height the split needs. */
fun Layout.stacked(): Int = when (this) {
    is Layout.Leaf -> 1
    is Layout.Split -> if (vertical) maxOf(first.stacked(), second.stacked()) else first.stacked() + second.stacked()
}
