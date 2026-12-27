package dev.nyx.android.link

import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.SampleFindings
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class FakePanelsTest {
    private fun test(body: suspend TestScope.(FakeFindingsLink) -> Unit) = runTest {
        val link = FakeFindingsLink(backgroundScope) { 0 }
        link.show(FakeFindingsLink.Scene.Findings)
        body(link)
    }

    private fun FakeFindingsLink.status(id: String) =
        reviews.value.valueOrNull()!!.flatMap { it.findings }.first { it.id == id }.status

    @Test
    fun `what the person says is kept`() = test { link ->
        link.acknowledge(SampleFindings.TWICE)
        assertEquals(Finding.Status.Acknowledged, link.status(SampleFindings.TWICE))
        link.dismiss(SampleFindings.TWICE)
        assertEquals(Finding.Status.Dismissed, link.status(SampleFindings.TWICE))
        link.reopen(SampleFindings.TWICE)
        assertEquals(Finding.Status.Open, link.status(SampleFindings.TWICE))
    }

    @Test
    fun `an agent that is asked repairs it after a while`() = test { link ->
        assertTrue(link.askRepair(listOf(SampleFindings.TWICE), 11, null).isSuccess)
        testScheduler.advanceTimeBy(100)
        assertEquals(Finding.Status.Assigned, link.status(SampleFindings.TWICE))
        testScheduler.advanceTimeBy(FakeFindingsLink.REPAIR_MS)
        testScheduler.runCurrent()
        assertEquals(Finding.Status.Resolved, link.status(SampleFindings.TWICE))
        assertTrue(link.repairDiff(SampleFindings.TWICE).isSuccess)
    }

    @Test
    fun `an agent that is gone cannot be asked`() = test { link ->
        assertTrue(link.askRepair(listOf(SampleFindings.TWICE), 999, null).isFailure)
        assertEquals(Finding.Status.Open, link.status(SampleFindings.TWICE))
    }
}
