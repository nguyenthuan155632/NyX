package dev.nyx.android.voice

import dev.nyx.android.voice.Recognisers.Place
import dev.nyx.android.voice.SpeechState.Phase
import dev.nyx.android.voice.SpeechState.Why
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class DictationTest {
    private companion object {
        const val VIETNAMESE = "vi-VN"
        const val ENGLISH = "en-US"
    }

    private inner class Ear(val place: Place) : Recogniser {
        var open = true
        var finished = false

        override fun start(language: String, again: Boolean, hearing: Hearing) {
            assertTrue("a closed one is not started", open)
            starts += Start(this, language, again, hearing)
        }

        override fun finish() {
            finished = true
        }

        override fun close() {
            open = false
        }
    }

    private class Start(val ear: Ear, val language: String, val again: Boolean, val hearing: Hearing)

    private val starts = mutableListOf<Start>()
    private val opened = mutableListOf<Ear>()
    private var places = listOf(Place.Phone, Place.Network)
    private val phone = object : Recognisers {
        override fun all() = places
        override fun open(place: Place) = Ear(place).also { opened += it }
    }

    private val hears get() = starts.last().hearing
    private lateinit var speech: Dictation
    private val now get() = speech.state.value

    private fun test(body: suspend TestScope.() -> Unit) = runTest {
        speech = Dictation(phone, backgroundScope) { testScheduler.currentTime }
        speech.start(VIETNAMESE)
        hears.ready()
        body()
    }

    private fun TestScope.pass(millis: Long = Dictation.GAP_MS + 1) {
        advanceTimeBy(millis)
        runCurrent()
    }

    /** It says nothing for a while, as a recogniser does before it gives up. */
    private fun TestScope.silence(millis: Long = 5_000) {
        pass(millis)
        hears.failed(Fault.Silence)
        pass()
    }

    @Test
    fun `it goes on after each pause and puts the pieces together`() = test {
        assertEquals(Phase.Listening, now.phase)
        hears.partial("xin")
        assertEquals("xin", now.text)
        hears.ended("xin chào")
        assertEquals("listening shows on between two pieces", Phase.Listening, now.phase)
        pass()
        assertEquals(2, starts.size)
        assertTrue("without a sound", starts.last().again)
        assertEquals(VIETNAMESE, starts.last().language)
        hears.ready()
        hears.partial("sửa")
        assertEquals("xin chào sửa", now.text)
        hears.ended("sửa lỗi này")
        assertEquals("xin chào sửa lỗi này", now.text)
        assertEquals("one recogniser is enough", 1, opened.size)
    }

    @Test
    fun `silence is no end, and what was understood before it stays`() = test {
        hears.partial("first")
        silence()
        repeat(3) { silence() }
        assertEquals(5, starts.size)
        assertEquals(Phase.Listening, now.phase)
        assertEquals("first", now.text)
    }

    @Test
    fun `a session in pieces does not write them twice`() = test {
        hears.partial("one")
        hears.piece("one")
        hears.partial("two")
        assertEquals("one two", now.text)
        hears.piece("two")
        hears.ended("one two")
        assertEquals("one two", now.text)
        pass()
        assertEquals(2, starts.size)
    }

    @Test
    fun `it ends when told to, with the last words`() = test {
        hears.ended("one")
        pass()
        hears.partial("tw")
        speech.finish()
        assertTrue(starts.last().ear.finished)
        assertEquals(Phase.Ending, now.phase)
        hears.ended("two")
        assertEquals(SpeechState(Phase.Heard, "one two"), now)
        assertFalse(opened.any { it.open })
        pass(10_000)
        assertEquals("and stays so", 2, starts.size)
    }

    @Test
    fun `a recogniser that never answers to that does not hold it up`() = test {
        hears.partial("one")
        speech.finish()
        pass(Dictation.LAST_WORDS_MS + 1)
        assertEquals(SpeechState(Phase.Heard, "one"), now)
        hears.ended("too late")
        assertEquals("one", now.text)
    }

    @Test
    fun `it can be told between two pieces`() = test {
        hears.ended("one")
        speech.finish()
        assertEquals(Phase.Heard, now.phase)
        pass()
        assertEquals(1, starts.size)
    }

    @Test
    fun `leaving the app lets go of the microphone at once and keeps the words`() = test {
        hears.partial("half a sen")
        speech.stop()
        assertEquals(SpeechState(Phase.Heard, "half a sen"), now)
        assertFalse(opened.any { it.open })
        pass(60_000)
        assertEquals(1, starts.size)
    }

    @Test
    fun `it goes on behind the words that are there`() = test {
        hears.partial("one")
        speech.stop()
        speech.start(ENGLISH, keep = true)
        hears.ended("two")
        assertEquals("one two", now.text)
        assertEquals(ENGLISH, starts.last().language)
        speech.start(ENGLISH)
        assertEquals("", now.text)
    }

    @Test
    fun `another language in the middle loses nothing`() = test {
        val vietnamese = hears
        vietnamese.partial("mở")
        speech.start(ENGLISH, keep = true)
        vietnamese.ended("mở tệp")
        hears.ended("the README")
        assertEquals("mở the README", now.text)
    }

    @Test
    fun `two minutes without a word end it, and it says so`() = test {
        repeat(23) { silence() }
        hears.partial("still here")
        repeat(23) { silence() }
        assertTrue(now.isOpen)
        repeat(2) { silence() }
        assertEquals(SpeechState(Phase.Heard, "still here", why = Why.Quiet), now)
        assertFalse(opened.any { it.open })
    }

    @Test
    fun `a language one recogniser lacks is heard by the other, and never as English`() = test {
        hears.failed(Fault.Language)
        assertEquals(Place.Network, starts.last().ear.place)
        assertEquals(VIETNAMESE, starts.last().language)
        hears.ended("xin chào")
        pass()
        assertEquals("not asked again", Place.Network, starts.last().ear.place)
        hears.failed(Fault.Language)
        assertEquals(Why.Language, now.why)
        assertEquals("xin chào", now.text)
        assertTrue(starts.all { it.language == VIETNAMESE })
    }

    @Test
    fun `it tries again after a failure, and gives up after some`() = test {
        for (fault in listOf(Fault.Network, Fault.Busy, Fault.Network)) {
            hears.failed(fault)
            assertTrue(now.isOpen)
            pass(3_000)
        }
        assertEquals(4, starts.size)
        hears.failed(Fault.Network)
        assertEquals(SpeechState(Phase.Failed, why = Why.Network), now)
        pass(60_000)
        assertEquals(4, starts.size)
    }

    @Test
    fun `words in between make up for the failures`() = test {
        repeat(6) {
            hears.failed(Fault.Busy)
            pass(3_000)
            hears.ended("word")
            pass()
        }
        assertTrue(now.isOpen)
    }

    @Test
    fun `one that gives up at once every time does not run in circles`() = test {
        for (time in 1..Dictation.MOST_TROUBLES) {
            hears.failed(Fault.Silence)
            pass(Dictation.AFTER_TROUBLE_MS * time)
        }
        assertEquals(Why.Broken, now.why)
        assertEquals(Dictation.MOST_TROUBLES, starts.size)
    }

    @Test
    fun `without permission it stops at once`() = test {
        hears.failed(Fault.NotAllowed)
        assertEquals(SpeechState(Phase.Failed, why = Why.NotAllowed), now)
    }

    @Test
    fun `a phone without recognisers says so`() = test {
        places = emptyList()
        speech.start(ENGLISH)
        assertEquals(Phase.Missing, now.phase)
    }
}
