package dev.nyx.android.screens

import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.findings.FindingsScreen
import dev.nyx.android.link.FindingsLink
import dev.nyx.android.link.fake.FakeFindingsLink
import dev.nyx.android.link.fake.FakeFindingsLink.Scene
import dev.nyx.android.link.fake.SampleFindings
import dev.nyx.android.main.Destination
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** Every page and state of the designs of the review findings. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class FindingsScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val link by lazy { FakeFindingsLink(mainScope()) { PANEL_NOW } }
    private var agents = SampleFindings.agents
    private val model by lazy {
        FindingsModel(object : FindingsLink by link {
            override fun agents() = agents
        })
    }

    private fun show(scene: Scene? = Scene.Findings, online: Boolean = true) {
        compose.show(theme == "dark") {
            PanelHost(Destination.Findings) { bottom, actions ->
                FindingsScreen(model, PANEL_NOW, online, bottom, actions)
            }
        }
        if (scene == null) return
        link.show(scene)
        compose.settle()
    }

    private fun open(id: String) {
        model.open(model.listed.first { it.id == id })
        compose.settle()
    }

    private fun take(name: String) = capture("findings-$name-$theme")

    private fun state(name: String, scene: Scene?, online: Boolean = true) {
        show(scene, online)
        take(name)
    }

    private fun opened(name: String, id: String, scene: Scene = Scene.Findings) {
        show(scene)
        open(id)
        take(name)
    }

    @Test
    fun list() = state("list", Scene.Findings)

    @Test
    fun open() = opened("open", SampleFindings.TWICE)

    @Test
    fun repaired() = opened("repaired", SampleFindings.TWICE, Scene.Repaired)

    @Test
    fun stale() = opened("stale", SampleFindings.CARD)

    @Test
    fun repair() {
        show(Scene.Repaired)
        open(SampleFindings.TWICE)
        model.showRepair()
        compose.settle()
        take("repair")
    }

    @Test
    fun ask() {
        show()
        open(SampleFindings.TWICE)
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Ask an agent to repair").performClick()
        compose.waitForIdle()
        take("ask")
        compose.onNodeWithText("See the request").performClick()
        compose.waitForIdle()
        take("ask-with-the-request")
    }

    @Test
    fun askNobody() {
        agents = emptyList()
        show()
        open(SampleFindings.TWICE)
        compose.mainClock.autoAdvance = true
        compose.onNodeWithText("Ask an agent to repair").performClick()
        compose.waitForIdle()
        take("ask-nobody")
        compose.onNodeWithText("No agent is running", substring = true).assertExists()
        compose.onNodeWithText("Send to", substring = true).assertDoesNotExist()
    }

    @Test
    fun empty() = state("empty", Scene.None)

    @Test
    fun stopped() = state("stopped", Scene.Stopped)

    @Test
    fun running() = state("running", Scene.Running)

    @Test
    fun loading() = state("loading", null)

    @Test
    fun failed() = state("failed", Scene.Failed)

    @Test
    fun openedWithoutTheMac() {
        state("never-read", null, online = false)
        compose.onNodeWithText("Nothing to show yet").assertExists()
        compose.onNodeWithText("You can read", substring = true).assertDoesNotExist()
    }

    @Test
    fun offline() = state("offline", Scene.Findings, online = false)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = state("landscape", Scene.Findings)

    @Test
    @Config(qualifiers = WIDE_TABLET)
    fun tablet() = state("tablet", Scene.Findings)

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
