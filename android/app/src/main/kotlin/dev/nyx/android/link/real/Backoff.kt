package dev.nyx.android.link.real

private val Pauses = longArrayOf(1_000, 2_000, 5_000, 10_000)

/** How long to wait before the next try, after [failures] tries in a row that failed. */
internal fun pauseAfter(failures: Int): Long = Pauses[failures.coerceIn(Pauses.indices)]
