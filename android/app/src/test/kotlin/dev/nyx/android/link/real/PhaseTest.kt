package dev.nyx.android.link.real

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LinkState.Reason
import org.junit.Assert.assertEquals
import org.junit.Test

class PhaseTest {
    private val Search = Move.Search("mac")

    private fun shown(vararg moves: Move): LinkState = moves.fold(Phase.Unpaired as Phase) { p, m -> p.after(m) }.shown

    @Test
    fun `pairing leads to the workspace`() {
        assertEquals(LinkState.Searching("mac"), shown(Search))
        assertEquals(LinkState.JustPaired("Mac"), shown(Search, Move.Pair("Mac")))
        assertEquals(LinkState.JustPaired("Mac"), shown(Search, Move.Pair("Mac"), Move.Up("Mac")))
        assertEquals(LinkState.Connected("Mac"), shown(Move.Pair("Mac"), Move.Up("Mac"), Move.Acknowledge))
        assertEquals(LinkState.Reconnecting("Mac", tried = false), shown(Move.Pair("Mac"), Move.Acknowledge))
        assertEquals(LinkState.Reconnecting("Mac"), shown(Move.Pair("Mac"), Move.Acknowledge, Move.Down()))
        assertEquals(LinkState.Connected("Mac"), shown(Move.Pair("Mac"), Move.Acknowledge, Move.Up("Mac")))
    }

    @Test
    fun `a session that is lost is found again, under the new name of the Mac`() {
        val paired = arrayOf(Move.Pair("Mac"), Move.Acknowledge, Move.Up("Mac"), Move.Down(lastSeen = 5))
        assertEquals(LinkState.Reconnecting("Mac", lastSeen = 5), shown(*paired))
        assertEquals(LinkState.Connected("Studio"), shown(*paired, Move.Up("Studio")))
    }

    @Test
    fun `cancelling never gives up a pairing`() {
        assertEquals(LinkState.Unpaired, shown(Search, Move.Cancel()))
        assertEquals(LinkState.Unpaired, shown(Search, Move.Fail(Reason.WrongCode), Move.Cancel()))
        assertEquals(LinkState.JustPaired("Mac"), shown(Search, Move.Pair("Mac"), Move.Cancel()))
        assertEquals(LinkState.Unpaired, shown(Move.Pair("Mac"), Move.Forget))
    }

    @Test
    fun `what comes too late changes nothing`() {
        assertEquals(LinkState.Unpaired, shown(Search, Move.Cancel(), Move.Fail(Reason.NotAnswering)))
        assertEquals(LinkState.Unpaired, shown(Move.Pair("Mac"), Move.Forget, Move.Up("Mac")))
        assertEquals(LinkState.Unpaired, shown(Move.Acknowledge))
    }

    @Test
    fun `what the Mac said stays until it is reached`() {
        val paired = arrayOf(Move.Pair("Mac"), Move.Acknowledge)
        assertEquals(LinkState.NotKnown("Mac"), shown(*paired, Move.Unknown, Move.Down(5)))
        assertEquals(LinkState.VersionMismatch("Mac"), shown(*paired, Move.OtherVersion, Move.Down(5)))
        assertEquals(LinkState.Connected("Mac"), shown(*paired, Move.Unknown, Move.Up("Mac")))
    }

    @Test
    fun `pairing again keeps the old pairing until it worked`() {
        val again = arrayOf(Move.Pair("Mac"), Move.Acknowledge, Move.Unknown, Move.Again("Mac"))
        assertEquals(LinkState.PairAgain("Mac"), shown(*again))
        assertEquals(LinkState.PairAgain("Mac"), shown(*again, Search, Move.Cancel("Mac")))
        assertEquals(LinkState.Reconnecting("Mac", tried = false), shown(*again, Move.Resume("Mac")))
        assertEquals(LinkState.JustPaired("Studio"), shown(*again, Search, Move.Pair("Studio")))
    }

    @Test
    fun `the pauses grow to ten seconds`() {
        assertEquals(listOf(1_000L, 2_000L, 5_000L, 10_000L, 10_000L), (0..4).map(::pauseAfter))
    }
}
