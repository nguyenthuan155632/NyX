package dev.nyx.android.link.fake

import dev.nyx.android.link.PhoneNote

/** What the agents of the sample show. */
internal object FakeNotes {
    private const val MINUTE_MS = 60_000L

    fun first(nowMs: Long): List<PhoneNote> = listOf(
        note(nowMs - 4 * MINUTE_MS, "Checkout, narrow", "The total stays in view while the list scrolls.", 21, PhoneNote.Size(1170, 2532)),
        note(nowMs - 38 * MINUTE_MS, "All 214 tests pass", null, 12, null),
        note(nowMs - 95 * MINUTE_MS, "Landing page, first draft", "Is the green too dark?", 21, PhoneNote.Size(1600, 1000)),
    )

    fun later(nowMs: Long) = note(nowMs, "Checkout, wide", "Both columns end at the same line now.", 21, PhoneNote.Size(1600, 1000))

    private fun note(atMs: Long, title: String, text: String?, pane: Long, picture: PhoneNote.Size?) =
        PhoneNote(atMs, title, text, pane, atMs / 1000, picture)
}
