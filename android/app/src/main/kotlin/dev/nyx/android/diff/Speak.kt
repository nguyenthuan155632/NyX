package dev.nyx.android.diff

/** [text] with what was [said] after it. */
fun joined(text: String, said: String): String =
    if (text.isEmpty() || text.last().isWhitespace()) text + said else "$text $said"
