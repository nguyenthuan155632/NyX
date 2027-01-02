package dev.nyx.android.council

import android.Manifest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import dev.nyx.android.MainActivity
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilOutcome
import dev.nyx.android.link.Feature
import dev.nyx.android.link.fake.FakeCouncilLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLink.Scene
import dev.nyx.android.link.fake.SampleCouncil
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.sampleLink
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.settle
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** From the workspace to a decision and an approval, with the sample Mac behind the real activity. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class CouncilFlowTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val container get() = (compose.activity.application as NyxApplication).container
    private val mac get() = container.council as FakeCouncilLink
    private val question = "What is sent between phone and Mac?"

    @Before
    fun connect() {
        shadowOf(compose.activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        compose.mainClock.autoAdvance = false
        compose.runOnUiThread {
            container.sampleLink().show(Scene.NothingWaiting)
            mac.show(FakeCouncilLink.Scene.Discussing)
        }
        pause()
    }

    private fun row() = mac.council(SampleCouncil.ID, null).value.valueOrNull()!!.row("d3")!!

    private fun pause(millis: Long = FakeLink.CHANGE_MS + 400) = compose.settle(millis)

    private fun tap(text: String) {
        compose.onNodeWithText(text).performClick()
        pause()
    }

    /** A list that scrolls by itself needs a clock that goes on. */
    private fun SemanticsNodeInteraction.bring(): SemanticsNodeInteraction {
        compose.mainClock.autoAdvance = true
        performScrollTo()
        compose.mainClock.autoAdvance = false
        return this
    }

    private fun bring(what: SemanticsMatcher) {
        compose.mainClock.autoAdvance = true
        compose.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToNode(what)
        compose.mainClock.autoAdvance = false
    }

    private fun sees(text: String) = compose.onNodeWithText(text).assertIsDisplayed()

    private fun gone(text: String) = compose.onNodeWithText(text).assertDoesNotExist()

    private fun open() = tap("Look at it")

    /** As a screen reader does: it cannot hold, so it presses twice. */
    private fun holdAloud(name: String) {
        compose.onNodeWithContentDescription(name).bring().performSemanticsAction(SemanticsActions.OnClick)
        pause(100)
        compose.onNodeWithContentDescription("Confirm").performSemanticsAction(SemanticsActions.OnClick)
        pause()
    }

    private fun decide() {
        open()
        tap("See it and decide")
        pause()
    }

    @Test
    fun `a point is decided, and then the plan is approved`() {
        decide()
        sees("Needs you")
        sees(question)
        holdAloud("Decide for it")
        assertEquals(CouncilDo.rule(SampleCouncil.discussing.row("d3")!!, true, ""), mac.done.single())
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        sees("The plan waits for your approval")
        tap("See the plan")
        holdAloud("Approve")
        assertEquals(CouncilDo.approve(SampleCouncil.approval.plan.hash), mac.done.last())
        sees("The plan is approved")
    }

    @Test
    fun `one press alone does nothing`() {
        decide()
        compose.onNodeWithContentDescription("Decide for it").bring().performSemanticsAction(SemanticsActions.OnClick)
        pause(100)
        compose.onNodeWithContentDescription("Confirm").assertExists()
        compose.mainClock.advanceTimeBy(7_000)
        pause(100)
        compose.onNodeWithContentDescription("Decide for it").assertExists()
        assertEquals(emptyList<Any>(), mac.done)
    }

    @Test
    fun `words of one of them are taken first and decided for then`() {
        decide()
        compose.onNodeWithText("Use these words").bring().performClick()
        pause()
        pause()
        val row = row()
        assertEquals("Each keystroke as an operation" to 3, row.text to row.n)
        gone("It has other words now than when you looked.")
        holdAloud("Decide for it")
        assertEquals(CouncilDo.rule(row, true, ""), mac.done.last())
    }

    @Test
    fun `what changed while it was looked at is not decided before it is read`() {
        decide()
        compose.runOnUiThread {
            mac.change { view -> view.copy(rows = view.rows.map { if (it.id == "d3") SampleCouncil.row("d3", 3, it.title, "Only what differs", it.sign, it.word, false) else it }) }
        }
        pause()
        sees("It has other words now than when you looked.")
        compose.onNodeWithContentDescription("Decide for it").bring().assertIsNotEnabled()
        compose.onNodeWithText("I have read it").bring().performClick()
        pause()
        holdAloud("Decide for it")
        assertEquals(CouncilDo.rule(row(), true, ""), mac.done.single())
    }

    @Test
    fun `a plan that is another by now is not approved`() {
        compose.runOnUiThread { mac.show(FakeCouncilLink.Scene.Approval) }
        pause()
        open()
        tap("See the plan")
        mac.refusal = CouncilOutcome.Refused("The plan is another one now, so nothing was approved.", isStale = true)
        holdAloud("Approve")
        sees("The plan is another one now, so nothing was approved.")
        assertEquals(emptyList<Any>(), mac.done)
    }

    @Test
    fun `without the Mac all can be read and nothing approved`() {
        decide()
        compose.runOnUiThread { container.sampleLink().show(Scene.Reconnecting) }
        pause()
        sees(question)
        compose.onNodeWithContentDescription("Decide for it").bring().assertIsNotEnabled()
        compose.onNodeWithText("The Mac is not connected, so nothing can be sent.").assertExists()
    }

    @Test
    fun `what had no answer is shown, and sent again only when it is wanted`() {
        open()
        mac.losesNext = true
        tap("Pause")
        sees("No answer came. Do you still want it? If it did arrive, it is not done twice.")
        pause(60_000)
        assertEquals(emptyList<Any>(), mac.done)
        tap("Send again")
        assertEquals(listOf(CouncilDo.pause), mac.done)
        gone("Send again")
        sees("Go on")
    }

    @Test
    fun `a message goes to one of them, and the next to both again`() {
        open()
        bring(hasText(question) and hasText("disputed"))
        compose.onNode(hasText(question) and hasText("disputed")).performClick()
        pause()
        pause()
        compose.onNodeWithContentDescription("To both").performTextInput("Do not give way")
        pause(100)
        compose.onNode(hasText("Claude Code") and hasClickAction()).performClick()
        pause()
        sees("Codex is not told.")
        compose.onNodeWithContentDescription("Send").performClick()
        pause()
        assertEquals(CouncilDo.whisper("a", "d3", "Do not give way"), mac.done.single())
        gone("Do not give way")
        compose.onNodeWithContentDescription("To both").assertExists()
    }

    @Test
    fun `older turns are read when they are scrolled to`() {
        open()
        bring(hasText(question) and hasText("disputed"))
        compose.onNode(hasText(question) and hasText("disputed")).performClick()
        pause()
        pause()
        sees("With a count the second one is asked. That is rare, but I would rather merge it.")
        val first = "Send each keystroke as an operation. Nothing is lost when both sides type."
        gone(first)
        compose.onAllNodes(hasScrollToNodeAction()).onFirst().performSemanticsAction(SemanticsActions.ScrollToIndex) { it(18) }
        repeat(3) { pause() }
        bring(hasText(first))
        sees(first)
    }

    @Test
    fun `a Mac without Councils shows none`() {
        sees("Look at it")
        compose.runOnUiThread { container.sampleLink().features.value = Feature.entries.toSet() - Feature.Council }
        pause()
        gone("Look at it")
        compose.runOnUiThread {
            container.sampleLink().features.value = Feature.entries.toSet()
            mac.show(FakeCouncilLink.Scene.None)
        }
        pause()
        gone("Look at it")
    }

    @Test
    fun `news are what changed since the last look`() {
        open()
        gone("1 point changed since you last looked")
        compose.onNodeWithContentDescription("Back").performClick()
        pause()
        compose.runOnUiThread { mac.change { view -> view.copy(rows = view.rows.map { if (it.id == "d5") it.copy(sign = "=", word = "agreed", settled = true) else it }) } }
        pause()
        open()
        sees("1 point changed since you last looked")
    }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun `on a tablet the point stands beside the plan`() {
        open()
        pause()
        sees("With a count the second one is asked. That is rare, but I would rather merge it.")
        compose.onNode(hasText("How long is a draft kept?")).performClick()
        pause()
        pause()
        sees("Nothing said yet")
        sees("Make the phone edit reviews")
    }
}
