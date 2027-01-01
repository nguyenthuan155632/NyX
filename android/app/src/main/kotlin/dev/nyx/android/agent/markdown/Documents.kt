package dev.nyx.android.agent.markdown

import android.util.LruCache
import androidx.compose.ui.text.AnnotatedString
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.words.plainSymbols

/**
 * The answers as they were read last, and their code with its colours. Both take long for a long answer, so they are
 * made once, ahead of the list that shows them, and not while it scrolls. Safe to use from any thread.
 */
object Documents {
    /** In characters, all together. */
    private const val MOST = 2_000_000

    private data class Code(val text: String, val language: String?, val colors: TerminalColors, val plain: Boolean)

    private val blocks = object : LruCache<String, List<Block>>(MOST) {
        override fun sizeOf(key: String, value: List<Block>) = key.length + 1
    }
    private val codes = object : LruCache<Code, AnnotatedString>(MOST) {
        override fun sizeOf(key: Code, value: AnnotatedString) = key.text.length + 1
    }

    fun of(markdown: String): List<Block> = blocks[markdown] ?: parseMarkdown(markdown).also { blocks.put(markdown, it) }

    /** With [plain] its symbols are letters. */
    fun code(text: String, language: String?, colors: TerminalColors, plain: Boolean = true): AnnotatedString {
        val key = Code(text, language, colors, plain)
        return codes[key] ?: coloured(if (plain) plainSymbols(text) else text, language, colors).also { codes.put(key, it) }
    }

    /** How much of [texts] was not read yet, in characters. */
    fun unread(texts: List<String>): Int = texts.sumOf { if (blocks[it] == null) it.length else 0 }

    fun read(texts: List<String>, colors: TerminalColors) = texts.forEach { colour(of(it), colors) }

    private fun colour(blocks: List<Block>, colors: TerminalColors): Unit = blocks.forEach {
        when (it) {
            is Block.Code -> code(it.text, it.language, colors)
            is Block.Quote -> colour(it.blocks, colors)
            else -> Unit
        }
    }
}
