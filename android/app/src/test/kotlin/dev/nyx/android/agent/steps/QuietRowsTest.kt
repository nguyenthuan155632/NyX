package dev.nyx.android.agent.steps

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import dev.nyx.android.agent.NoticeLine
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.AgentItem.Notice
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.link.NoticeKind
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class QuietRowsTest {
    @get:Rule
    val compose = createComposeRule()

    private val SemanticsNodeInteraction.top get() = getUnclippedBoundsInRoot().top.value

    @Test
    fun `every quiet row is as far from the next as in a log`() {
        val work = listOf(Thought("t", "Hm.", seconds = 4), Step("s", Step.Kind.Run, "Ran pnpm test"), Step("e", Step.Kind.Edit, "Created sample.py"))
        compose.setContent {
            NyxTheme {
                Column {
                    StepGroup(work, open = true, onToggle = {}, onStep = {})
                    NoticeLine(Notice("a", NoticeKind.Info, "Goal not yet met… continuing")) {}
                    NoticeLine(Notice("b", NoticeKind.Info, "Allowed by PermissionRequest hook", "More")) {}
                }
            }
        }
        val rows = listOf("Thought for 4s", "Ran pnpm test", "Created sample.py", "Goal not yet met… continuing", "Allowed by PermissionRequest hook")
        val tops = rows.map { compose.onNodeWithText(it).top }
        // A row that leads nowhere is as high as its words in the tree, so only the distance over both counts.
        assertEquals(listOf(30f, 30f), tops.take(3).zipWithNext { a, b -> b - a })
        assertEquals("from the last step over a notice to the next", 60f, tops[4] - tops[2], 1f)
    }
}
