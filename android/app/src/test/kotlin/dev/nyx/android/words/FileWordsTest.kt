package dev.nyx.android.words

import dev.nyx.android.design.Glyphs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class FileWordsTest {
    @Test
    fun `a size is short`() {
        fun size(bytes: Long) = fileSize(bytes, phoneWords())
        assertEquals("0 B", size(0))
        assertEquals("1023 B", size(1023))
        assertEquals("47 KB", size(48_000))
        assertEquals("1 MB", size(1024L * 1024 - 1))
        assertEquals("3.4 MB", size(3_600_000))
        assertEquals("32 MB", size(32L * 1024 * 1024))
    }

    @Test
    fun `the end of a name tells what it is`() {
        assertSame(Glyphs.Archive, fileGlyph("logs.tar.GZ"))
        assertSame(Glyphs.TextFile, fileGlyph("notes.md"))
        assertSame(Glyphs.File, fileGlyph("Makefile"))
        assertSame(Glyphs.File, fileGlyph(null))
    }
}
