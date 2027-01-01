package dev.nyx.android.projects

import dev.nyx.android.link.Projects
import dev.nyx.android.link.TabsLink
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Where the answer to a change is heard, and what it changes. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ProjectsModelTest {
    private val said = mutableListOf<String>()
    private val mac = Mac()
    private val model = projectsModelOf(mac) { said += it }
    private val code = SOME_PROJECTS[1]

    private fun refuses() = mac.answer.complete(Result.failure(IllegalStateException("NyX is busy.")))

    @Test
    fun `a change that was made counts, whatever was known before`() {
        model.remove(code)
        mac.answer.complete(Result.success(Projects(SOME_PROJECTS - code)))
        assertEquals(1, model.changes)
        model.read()
        assertEquals("the same read again", 1, model.changes)
    }

    @Test
    fun `a refusal stands where the folders are in view`() {
        model.inView = true
        model.remove(code)
        refuses()
        assertEquals(code.id to "NyX is busy.", model.refused?.id to model.refused?.why)
        assertFalse(model.refused!!.missed)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `the sheet has a place for one that was missed`() {
        model.hasSheet = true
        model.remove(code)
        refuses()
        assertTrue(model.refused!!.missed)
        assertEquals(emptyList<String>(), said)
    }

    @Test
    fun `without a place for it, it is said with the folder`() {
        model.inView = true
        model.remove(code)
        model.inView = false
        refuses()
        assertNull(model.refused)
        assertEquals(listOf("~/code: NyX is busy."), said)
    }

    private class Mac : TabsLink by ProjectsMac(Projects(SOME_PROJECTS)) {
        val answer = CompletableDeferred<Result<Projects>>()
        private var now = Projects(SOME_PROJECTS)
        override suspend fun projects() = Result.success(now)
        override suspend fun removeProjects(id: String) = answer.await().onSuccess { now = it }
    }
}
