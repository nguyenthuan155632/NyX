package dev.nyx.android.settings

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
import dev.nyx.android.words.phoneWords
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SettingsWordsTest {
    private val words = phoneWords()
    private val now = 1_797_604_320L // 18 December 2026, 14:32 UTC
    private val info = MacInfo("Mac", "mac", "100.64.0.12", MacInfo.Route.Tailscale, now, lastSeen = null)

    @Test
    fun `a Mac is connecting for a while, then offline since it was last seen`() {
        val gone = info.copy(lastSeen = now - 10)
        val state = LinkState.Reconnecting("Mac")
        assertEquals(MacStatus.Connecting("Mac"), macStatus(state, gone, now))
        assertEquals(MacStatus.Offline("Mac", now - 10), macStatus(state, gone, now + 60))
        assertEquals(MacStatus.Connecting("Mac"), macStatus(state, gone, now + 60, triedAt = now + 55))
        assertEquals(MacStatus.Offline("Mac", null), macStatus(state, null, now))
        assertEquals(MacStatus.None, macStatus(LinkState.Unpaired, null, now))
        assertEquals(MacStatus.None, macStatus(LinkState.Checking, null, now))
        // Still paired, so its page has to stay within reach.
        assertEquals(MacStatus.Offline("Mac", null), macStatus(LinkState.VersionMismatch("Mac", "2.2", "2.4"), null, now))
    }

    @Test
    fun `the lines about the Mac`() {
        fun line(status: MacStatus, hours24: Boolean = true) = macLine(status, now, words, hours24, ZoneOffset.UTC)
        assertEquals("Connected through Tailscale", line(macStatus(LinkState.Connected("Mac"), info, now)))
        assertEquals("Offline since 14:32", line(MacStatus.Offline("Mac", now)))
        assertEquals("Offline since 17 December, 14:32", line(MacStatus.Offline("Mac", now - 86_400)))
        assertEquals("Offline since 17 December, 2:32 PM", line(MacStatus.Offline("Mac", now - 86_400), hours24 = false))
        assertEquals("None paired yet", line(MacStatus.None))
        assertEquals("18 December 2026", day(now, ZoneOffset.UTC))
    }

    @Test
    fun `the lines about the look`() {
        assertEquals("JetBrains Mono, 12.5 pt, dark", terminalLine(TerminalText(), words))
        assertEquals("13 pt", points(13f, words))
        assertEquals("14 keys", keyRowLine(KeyRow(), words))
        assertEquals("1 key", keyRowLine(KeyRow(listOf(Key.Esc)), words))
        assertEquals(51, columns(412f, 12.5f))
        assertEquals(39, columns(412f, 12.5f, fontScale = 1.3f))
    }

    @Test
    fun `the line about notifications`() {
        val choices = NotificationChoices()
        assertEquals("Answers and finished work", notificationsLine(choices, true, words))
        assertEquals("Not allowed on this phone", notificationsLine(choices, false, words))
        val answers = choices.copy(finishes = false, stopsWithError = false)
        assertEquals("Answers only", notificationsLine(answers, true, words))
        assertEquals("Finished work only", notificationsLine(choices.copy(needsAnswer = false), true, words))
        assertEquals("Progress pictures only", notificationsLine(answers.copy(needsAnswer = false), true, words))
        assertEquals("Off", notificationsLine(answers.copy(needsAnswer = false, progressPictures = false), true, words))
    }

    @Test
    fun `a voice language is missing only when the recogniser says so`() {
        val offer = VoiceOffer(ready = listOf("en-GB"), downloadable = listOf("ja-JP"))
        assertEquals(VoiceStatus("en-US", "English (US)"), voiceStatus(null, "en-US", null, words))
        assertFalse(voiceStatus("ja-JP", "en-US", VoiceOffer(), words).missing)
        assertFalse(voiceStatus("en-VN", "en-US", offer, words).missing)
        val missing = voiceStatus("ja-JP", "en-US", offer, words)
        assertEquals("Japanese isn’t on this phone yet", missing.line)
        assertTrue(missing.missing)
        assertTrue(missing.canBeEnglish)
        assertFalse(voiceStatus("en-US", "en-US", VoiceOffer(downloadable = listOf("en-US")), words).canBeEnglish)
        val coming = offer.copy(downloadable = emptyList(), downloading = listOf("ja-JP"))
        assertTrue(voiceStatus("ja-JP", "en-US", coming, words).downloading)
    }

    @Test
    fun `languages are named, found and replaced`() {
        assertEquals("Vietnamese (Vietnam)", languageName("vi-VN"))
        assertEquals("English (UK)", languageName("en-GB"))
        assertEquals("Japanese", languageName("ja"))
        assertEquals(listOf("fr-FR", "de-DE"), findLanguages(listOf("de-DE", "fr-FR", "ja-JP"), "r").sortedDescending().take(2))
        assertEquals("en-GB", englishTag(VoiceOffer(ready = listOf("de-DE", "en-GB"))))
        assertEquals("en-US", englishTag(null))
        assertEquals("ja-JP", downloadTag("ja", VoiceOffer(downloadable = listOf("ja-JP"))))
    }
}
