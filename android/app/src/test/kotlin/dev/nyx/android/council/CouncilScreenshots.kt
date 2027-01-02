package dev.nyx.android.council

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilEntry
import dev.nyx.android.link.CouncilEvidence
import dev.nyx.android.link.CouncilPoint
import dev.nyx.android.link.CouncilStance
import dev.nyx.android.link.CouncilTap
import dev.nyx.android.link.CouncilTurn
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.fake.FakeCouncilLink.Companion.entry
import dev.nyx.android.link.fake.SampleCouncil
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.FOLDABLE
import dev.nyx.android.screens.LARGE_TABLET
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.PHONE_LANDSCAPE
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.readAloud
import dev.nyx.android.screens.show
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000L

/** Every page of a Council in each of its states. Each is read as a screen reader does as well. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class CouncilScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(name: String, fontScale: Float = 1f, content: @Composable (Dp) -> Unit) {
        compose.show(theme == "dark", fontScale) { MainFrame(null as Destination?, 0, {}) { content(it) } }
        compose.mainClock.advanceTimeBy(600)
        capture("$name-$theme")
        assertTrue(compose.readAloud() > 3)
    }

    @Test
    fun discussing() = picture("council") { Page(it) }

    @Test
    fun discussingLargeFont() = picture("council-large-font", 2f) { Page(it) }

    @Test
    fun news() = picture("council-news") { Page(it, news = listOf("d2", "d5")) }

    @Test
    fun approval() = picture("council-approval") { Page(it, SampleCouncil.approval) }

    @Test
    fun built() = picture("council-built") { Page(it, SampleCouncil.built) }

    @Test
    fun paused() = picture("council-paused") { Page(it, SampleCouncil.discussing.copy(paused = true, frozen = true, cut = listOf("tasks"), of = 140)) }

    @Test
    fun offline() = picture("council-offline") { Page(it, online = false) }

    @Test
    fun noAnswer() = picture("council-no-answer") { Page(it, taps = TAPS) }

    @Test
    fun new() = picture("council-new") { Page(it, SampleCouncil.second) }

    @Test
    fun onTheHomeScreen() = picture("council-home") { Home(listOf(SampleCouncil.discussing.entry(), SampleCouncil.second.entry())) }

    @Test
    fun onTheHomeScreenWhenNothingWaits() = picture("council-home-quiet", 2f) { Home(listOf(SampleCouncil.second.entry())) }

    @Test
    fun loading() = picture("council-loading") { Page(it, council = Loaded.Loading) }

    @Test
    fun offlineUnread() = picture("council-offline-unread") { Page(it, council = Loaded.Loading, online = false) }

    @Test
    fun failed() = picture("council-failed") { Page(it, council = Loaded.Failed("There is no such Council.")) }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun landscape() = picture("landscape-council") { Page(it) }

    @Test
    @Config(qualifiers = FOLDABLE)
    fun foldable() = picture("foldable-council") { Wide(it) }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun tablet() = picture("tablet-council") { Wide(it) }

    @Test
    fun talk() = picture("council-talk") { Talk(it) }

    @Test
    fun talkLargeFont() = picture("council-talk-large-font", 2f) { Talk(it) }

    @Test
    fun whisper() = picture("council-talk-whisper") { Talk(it, to = Receiver.One("a"), draft = "Do not give way so fast") }

    @Test
    fun talkOffline() = picture("council-talk-offline") { Talk(it, online = false, draft = "What about an edit in the train?", taps = TAPS.takeLast(1)) }

    @Test
    fun talkEmpty() = picture("council-talk-empty") { Talk(it, Loaded.Ready(emptyList()), decision = "d5") }

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun talkLandscape() = picture("landscape-council-talk") { Talk(it) }

    @Test
    fun decision() = picture("council-decision") { Decision(it) }

    @Test
    fun decisionLargeFont() = picture("council-decision-large-font", 2f) { Decision(it) }

    @Test
    fun decisionChanged() = picture("council-decision-changed") { Decision(it, looked = "d3@1#000000") }

    @Test
    fun decisionOffline() = picture("council-decision-offline") { Decision(it, online = false) }

    @Test
    @Config(qualifiers = "w412dp-h1700dp-xhdpi")
    fun decisionWhole() = picture("council-decision-whole") { Decision(it) }

    @Test
    @Config(qualifiers = LARGE_TABLET)
    fun decisionTablet() = picture("tablet-council-decision") { Decision(it) }

    @Test
    fun plan() = picture("council-plan") { Plan(it) }

    @Test
    fun planChanged() = picture("council-plan-changed") { Plan(it, looked = "another") }

    @Test
    fun planCut() = picture("council-plan-cut") { bottom -> Plan(bottom, SampleCouncil.approval.run { copy(needs = needs.map { it.copy(cut = listOf("changed")) }) }) }

    @Test
    fun planOffline() = picture("council-plan-offline") { Plan(it, online = false) }

    @Test
    fun planHolds() = picture("council-plan-holds") { Plan(it, SampleCouncil.built) }

    @Test
    fun planNotReady() = picture("council-plan-not-ready") { Plan(it, SampleCouncil.discussing) }

    @Test
    fun evidence() = picture("council-evidence") { Shown(it, Loaded.Ready(SampleCouncil.evidence)) }

    @Test
    fun evidenceFailed() = picture("council-evidence-failed") { Shown(it, Loaded.Failed("Couldn’t read it: the Mac did not answer in time.")) }

    @Test
    fun more() = picture("council-more") {
        Page(it)
        MoreSheet(SampleCouncil.discussing, true, {}, {}) {}
    }

    @Test
    fun landing() = picture("council-landing") {
        Page(it, SampleCouncil.built)
        LandingSheet(SampleCouncil.built, true, {}) {}
    }

    @Test
    fun reject() = picture("council-reject") {
        Decision(it)
        RejectSheet(SampleCouncil.discussing.row("d3")!!, true, {}) {}
    }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

private val TAPS = listOf(
    CouncilTap("op_1", SampleCouncil.ID, what = CouncilDo.rule(SampleCouncil.discussing.row("d3")!!, true, ""), made = NOW * 1000, state = CouncilTap.State.Asks),
    CouncilTap("op_2", SampleCouncil.ID, what = CouncilDo.approve("7be2"), made = NOW * 1000, state = CouncilTap.State.Stale),
    CouncilTap("op_3", SampleCouncil.ID, what = CouncilDo.say("d3", "Which of the two is less work?"), made = NOW * 1000, state = CouncilTap.State.Lost),
)

private fun around(bottom: Dp, online: Boolean) = Around("MacBook Pro", online, NOW - 60, NOW, bottom, {}, {}, {})

private val Nothing = TapActions({}, {})

private val Leads = CouncilActions({}, {}, {}, {}, {}, {}, {}, {}, {}, Nothing)

@Composable
private fun Page(
    bottom: Dp,
    view: CouncilView = SampleCouncil.discussing,
    online: Boolean = true,
    taps: List<CouncilTap> = emptyList(),
    news: List<String> = emptyList(),
    council: Loaded<CouncilView> = Loaded.Ready(view),
) = CouncilScreen(CouncilPageView(around(bottom, online), council, taps, news, false, null), Leads, {})

@Composable
private fun Wide(bottom: Dp) = CouncilScreen(CouncilPageView(around(bottom, true), Loaded.Ready(SampleCouncil.discussing), emptyList(), emptyList(), false, null), Leads, {}, "d3") { Pane(it, bottom) }

private val PointLeads = PointActions({}, {}, {}, {}, {}, {}, {}, Nothing)

@Composable
private fun Pane(
    view: CouncilView,
    bottom: Dp,
    turns: Loaded<List<CouncilTurn>> = Loaded.Ready(SampleCouncil.turns(NOW * 1000).takeLast(6)),
    decision: String = "d3",
    to: Receiver = Receiver.Both,
    draft: String = "",
    online: Boolean = true,
    taps: List<CouncilTap> = emptyList(),
) = PointPane(view, PointView(decision, turns, false, false, draft, to, taps, online, false), PointLeads, around(bottom, online))

@Composable
private fun Talk(
    bottom: Dp,
    turns: Loaded<List<CouncilTurn>> = Loaded.Ready(SampleCouncil.turns(NOW * 1000).takeLast(6)),
    decision: String = "d3",
    to: Receiver = Receiver.Both,
    draft: String = "",
    online: Boolean = true,
    taps: List<CouncilTap> = emptyList(),
) = CouncilFrame("Discussion", around(bottom, online), Loaded.Ready(SampleCouncil.discussing), null, {}) { Pane(it, bottom, turns, decision, to, draft, online, taps) }

private val POINT = SampleCouncil.discussing.row("d3")!!.run {
    CouncilPoint(
        id, revision, title, text.orEmpty(), "No edit is lost in 200 tries", word, sign,
        listOf(CouncilStance(SampleCouncil.CLAUDE, "object", "Two edits at once ask the person too often"), CouncilStance(SampleCouncil.CODEX, "agree")),
    )
}

@Composable
private fun Decision(bottom: Dp, online: Boolean = true, looked: String? = POINT.revision) = DecisionScreen(
    DecisionView(around(bottom, online), Loaded.Ready(SampleCouncil.discussing), "d3", Loaded.Ready(POINT), looked, emptyList(), false, null),
    DecisionActions({}, { _, _ -> }, {}, {}, {}, {}, {}, {}, {}, Nothing, {}),
)

@Composable
private fun Plan(bottom: Dp, view: CouncilView = SampleCouncil.approval, online: Boolean = true, looked: String? = view.plan.hash) =
    PlanScreen(PlanView(around(bottom, online), Loaded.Ready(view), looked, emptyList(), false, null), PlanActions({}, {}, {}, {}, Nothing, {}))

@Composable
private fun Home(all: List<CouncilEntry>) = LazyColumn(Modifier.padding(16.dp, 60.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) { councilCards(CouncilEntries(all) {}) }

@Composable
private fun Shown(bottom: Dp, evidence: Loaded<CouncilEvidence>) = EvidenceScreen(evidence, around(bottom, true)) {}
