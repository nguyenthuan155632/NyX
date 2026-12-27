package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.real.ScriptedMac.Companion.NAME
import dev.nyx.android.link.real.ScriptedMac.Companion.TAILSCALE
import dev.nyx.android.words.phoneWords
import kotlin.random.Random
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Whoever asks for the Mac, whenever a connection opens or is lost: there is one session, and it is the one in use. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class KeeperOrderTest {
    @Test
    fun `there is never a session that nobody uses, and in the end there is one`() = repeat(1_500, ::oneOrder)

    private fun oneOrder(seed: Int) = runTest {
        val dice = Random(seed)
        val log = mutableListOf<String>()
        val mac = ScriptedMac().apply { devices += "device 1" }
        val wakes = MutableSharedFlow<Unit>(extraBufferCapacity = 64)
        val store = MemoryStore(Pairing(Credentials("device 1", "key"), "Studio", listOf(NAME, TAILSCALE).take(dice.nextInt(1, 3))))
        val link = RustLink(
            mac, store, ScriptedNetwork(), wakes, Phone("Pixel", "0.1.0"), phoneWords(), DialRules(local = false), backgroundScope,
            now = { currentTime / 1000 }, clock = { currentTime },
        )
        fun story(what: String) = "seed $seed: $what\n${log.joinToString("\n")}\nopen ${mac.open.keys}, used ${link.wire.session.value?.handle}, ${link.state.value}"
        fun pass(ms: Long) {
            advanceTimeBy(ms)
            runCurrent()
            val used = link.wire.session.value?.handle
            assertEquals(story("open, and used"), setOfNotNull(used), mac.open.keys.toSet())
            assertEquals(story("it says what is so"), used != null, link.state.value is LinkState.Connected)
        }
        repeat(dice.nextInt(5, 40)) {
            when (dice.nextInt(10)) {
                0, 1, 2, 3 -> repeat(dice.nextInt(1, 5)) { wakes.tryEmit(Unit) }.also { log += "$currentTime wakes" }
                4, 5 -> {
                    mac.connectMs = listOf(10L, 900, 4_900, 5_100, 9_000, 19_000, 60_000).random(dice)
                    log += "$currentTime opens in ${mac.connectMs}"
                }
                6 -> mac.vanish().also { log += "$currentTime gone" }
                7 -> {
                    log += "$currentTime there"
                    mac.addrs = setOf(NAME, TAILSCALE)
                }
                8 -> {
                    log += "$currentTime dead ${!mac.dead}"
                    mac.dead = !mac.dead
                }
                9 -> {
                    log += "$currentTime another keeper"
                    link.pairAgain()
                    if (dice.nextBoolean()) runCurrent()
                    link.cancel()
                }
            }
            pass(listOf(0L, 10, 500, 3_000, 5_000, 12_000, 40_000).random(dice))
        }
        log += "$currentTime all is well"
        mac.dead = false
        mac.addrs = setOf(NAME, TAILSCALE)
        mac.connectMs = 100
        // The longest pause, and what was begun before it.
        pass(120_000)
        assertTrue(story("it is there in the end"), link.state.value is LinkState.Connected)
    }
}
