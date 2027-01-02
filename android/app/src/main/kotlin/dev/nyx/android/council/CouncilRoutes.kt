package dev.nyx.android.council

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import androidx.navigation.toRoute
import dev.nyx.android.AppContainer
import dev.nyx.android.R
import dev.nyx.android.design.WindowShape
import dev.nyx.android.design.windowShape
import dev.nyx.android.link.CouncilDo
import dev.nyx.android.link.CouncilRow
import dev.nyx.android.link.CouncilView
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.main.backFrom
import dev.nyx.android.main.currentTime
import dev.nyx.android.main.from
import kotlinx.serialization.Serializable

/** One Council. [branch] is null for the main one, here and below. */
@Serializable
data class CouncilRoute(val council: String, val branch: String? = null)

/** What was said about [decision], or about none when it is empty. [to] is the seat that is written to first. */
@Serializable
data class CouncilPointRoute(val council: String, val branch: String? = null, val decision: String = "", val to: String? = null)

@Serializable
data class CouncilDecisionRoute(val council: String, val branch: String? = null, val decision: String)

@Serializable
data class CouncilPlanRoute(val council: String, val branch: String? = null)

@Serializable
data class CouncilEvidenceRoute(val council: String, val branch: String? = null, val evidence: String)

fun NavGraphBuilder.councilPages(nav: NavHostController, container: AppContainer, macName: String, bottom: Dp, openSettings: () -> Unit) {
    composable<CouncilRoute> { entry ->
        val route = entry.toRoute<CouncilRoute>()
        CouncilPage(nav, entry, container, route.council, route.branch, around(nav, entry, container, macName, bottom, openSettings))
    }
    composable<CouncilPointRoute> { entry ->
        val route = entry.toRoute<CouncilPointRoute>()
        PointPage(nav, entry, container, route, around(nav, entry, container, macName, bottom, openSettings))
    }
    composable<CouncilDecisionRoute> { entry ->
        DecisionPage(nav, entry, container, entry.toRoute(), around(nav, entry, container, macName, bottom, openSettings))
    }
    composable<CouncilPlanRoute> { entry ->
        PlanPage(nav, entry, container, entry.toRoute(), around(nav, entry, container, macName, bottom, openSettings))
    }
    composable<CouncilEvidenceRoute> { entry ->
        val route = entry.toRoute<CouncilEvidenceRoute>()
        val model = viewModel { EvidenceModel(route.council, route.branch, route.evidence, container.council, container.words) }
        LaunchedEffect(model) { model.read() }
        EvidenceScreen(model.evidence, around(nav, entry, container, macName, bottom, openSettings), model::read)
    }
}

@Composable
private fun around(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, macName: String, bottom: Dp, openSettings: () -> Unit): Around {
    val state by container.link.state.collectAsStateWithLifecycle()
    return Around(
        macName,
        state is LinkState.Connected,
        (state as? LinkState.Reconnecting)?.lastSeen,
        currentTime(state),
        bottom,
        nav.backFrom(entry),
        container.link::retry,
    ) { nav.from(entry, openSettings) }
}

@Composable
private fun councilModel(container: AppContainer, council: String, branch: String?) =
    viewModel(key = "council $council $branch") { CouncilModel(council, branch, container.council, container.councilSeen) }

private fun CouncilModel.tapActions() = TapActions(::again, ::letGo)

@Composable
private fun CouncilPage(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, id: String, branch: String?, around: Around) {
    val model = councilModel(container, id, branch)
    val council by model.view.collectAsStateWithLifecycle()
    val taps by model.taps.collectAsStateWithLifecycle()
    TellOpenCouncil(container, id)
    val now = council.valueOrNull()
    // What is news stays so for as long as the page is open.
    LifecycleStartEffect(now) {
        onStopOrDispose { if (now != null) model.looked(now) }
    }
    var sheet by rememberSaveable { mutableStateOf<CouncilSheet?>(null) }
    var lost by rememberSaveable { mutableStateOf<String?>(null) }
    val shape = windowShape()
    val isWide = shape == WindowShape.TwoPane || shape == WindowShape.Large
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    fun go(route: Any) = nav.from(entry) { nav.navigate(route) { launchSingleTop = true } }
    val actions = CouncilActions(
        act = { model.act(it) },
        openPoint = { if (isWide) chosen = it else go(CouncilPointRoute(id, branch, it)) },
        openDecision = { go(CouncilDecisionRoute(id, branch, it)) },
        openPlan = { go(CouncilPlanRoute(id, branch)) },
        // Another branch takes the place of this one, so that Back leads out of the Council.
        openBranch = { other -> nav.from(entry) { nav.navigate(CouncilRoute(id, other)) { popUpTo<CouncilRoute> { inclusive = true } } } },
        write = { go(CouncilPointRoute(id, branch, "", it)) },
        openMore = { sheet = CouncilSheet.More },
        openLanding = { sheet = CouncilSheet.Landing },
        openLost = { lost = it },
        taps = model.tapActions(),
    )
    val page = CouncilPageView(around, council, taps, now?.newsSince(model.before).orEmpty(), model.busy != null, model.said)
    val first = chosen ?: now?.needs?.firstOrNull { it.urgent && now.row(it.on) != null }?.on ?: now?.rows?.firstOrNull { !it.settled }?.id ?: now?.rows?.firstOrNull()?.id ?: ""
    CouncilScreen(page, actions, model::hush, first, if (!isWide) null else { view -> Beside(nav, entry, container, view, first, model, around) })
    val can = around.online && model.busy == null
    if (now != null) {
        when (sheet) {
            CouncilSheet.More -> MoreSheet(now, can, { sheet = null }, actions.openPlan) { model.act(it) }
            CouncilSheet.Landing -> LandingSheet(now, can, { sheet = null }) { model.act(it) }
            else -> Unit
        }
        lost?.let { seat -> LostSheet(now, seat, can, { lost = null }) { model.act(it) } }
    }
}

/** The point that is chosen, in the second column of a wide screen. */
@Composable
private fun Beside(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, view: CouncilView, decision: String, model: CouncilModel, around: Around) =
    Point(nav, entry, container, view, decision, null, model, around)

@Composable
private fun PointPage(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, route: CouncilPointRoute, around: Around) {
    val model = councilModel(container, route.council, route.branch)
    val council by model.view.collectAsStateWithLifecycle()
    TellOpenCouncil(container, route.council)
    val title = stringResource(if (route.decision.isEmpty()) R.string.council_open_talk else R.string.council_talk)
    CouncilFrame(title, around, council, model.said, model::hush) { Point(nav, entry, container, it, route.decision, route.to, model, around) }
}

@Composable
private fun Point(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, council: CouncilView, decision: String, first: String?, model: CouncilModel, around: Around) {
    val point = viewModel(key = "point ${model.council} ${model.branch} $decision") {
        PointModel(model.council, model.branch, decision, container.council, container.words, createSavedStateHandle())
    }
    val taps by model.taps.collectAsStateWithLifecycle()
    // The Mac tells how many turns there are, and the turns themselves are read only while they are looked at.
    val count = if (decision.isEmpty()) council.talk else council.row(decision)?.turns
    LaunchedEffect(point, count, around.online) { if (around.online) point.read() }
    var seat by rememberSaveable(decision) { mutableStateOf(first) }
    var sealed by rememberSaveable(decision) { mutableStateOf(false) }
    val to = when {
        sealed -> Receiver.Sealed
        else -> seat?.takeIf { council.seat(it)?.isGone == false }?.let { Receiver.One(it) } ?: Receiver.Both
    }
    val about = decision.takeIf { it.isNotEmpty() }
    fun sent() {
        point.draft = ""
        seat = null
        sealed = false
    }
    val view = PointView(
        decision, point.turns, point.more, point.readsOlder, point.draft, to,
        taps.filter { it.isSaidAbout(about) }, around.online, model.busy != null,
    )
    val actions = PointActions(
        write = { point.draft = it },
        choose = {
            sealed = it == Receiver.Sealed
            seat = (it as? Receiver.One)?.seat
        },
        send = {
            val text = point.draft.trim()
            val what = when (to) {
                Receiver.Both -> CouncilDo.say(about, text)
                is Receiver.One -> CouncilDo.whisper(to.seat, about, text)
                Receiver.Sealed -> CouncilDo.askSealed(about, text)
            }
            model.act(what, kept = ::sent) {
                sent()
                point.read()
            }
        },
        readOlder = point::readOlder,
        readAgain = point::read,
        openEvidence = { nav.from(entry) { nav.navigate(CouncilEvidenceRoute(model.council, model.branch, it)) } },
        openDecision = { nav.from(entry) { nav.navigate(CouncilDecisionRoute(model.council, model.branch, it)) { launchSingleTop = true } } },
        taps = model.tapActions(),
    )
    PointPane(council, view, actions, around)
}

@Composable
private fun DecisionPage(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, route: CouncilDecisionRoute, around: Around) {
    val model = councilModel(container, route.council, route.branch)
    val council by model.view.collectAsStateWithLifecycle()
    val taps by model.taps.collectAsStateWithLifecycle()
    TellOpenCouncil(container, route.council)
    val point = viewModel(key = "decision") { PointModel(route.council, route.branch, route.decision, container.council, container.words, createSavedStateHandle()) }
    val row = council.valueOrNull()?.row(route.decision)
    LaunchedEffect(row?.revision, row?.word, around.online) { if (around.online && row != null) point.read(talk = false) }
    var looked by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(row?.revision) { if (looked == null) looked = row?.revision }
    var sheet by rememberSaveable { mutableStateOf<CouncilSheet?>(null) }
    var start by rememberSaveable { mutableStateOf("") }
    val reword = { at: CouncilRow, text: String ->
        // The person knows these words: they are its own, or stood on the page.
        model.act(CouncilDo.reword(at, text)) { done -> done.revision?.let { looked = it } }
    }
    val view = DecisionView(
        around, council, route.decision, point.point, looked,
        taps.filter { CouncilDo.part(it.what, "decision") == route.decision }, model.busy != null, model.said,
    )
    DecisionScreen(
        view,
        DecisionActions(
            act = { model.act(it) },
            reword = reword,
            ownWords = {
                start = it
                sheet = CouncilSheet.OwnWords
            },
            reject = { sheet = CouncilSheet.Reject },
            reopen = { sheet = CouncilSheet.Reopen },
            lookedAt = { looked = it },
            readAgain = { point.read(talk = false) },
            openTalk = { nav.from(entry) { nav.navigate(CouncilPointRoute(route.council, route.branch, route.decision)) { launchSingleTop = true } } },
            openEvidence = { nav.from(entry) { nav.navigate(CouncilEvidenceRoute(route.council, route.branch, it)) } },
            taps = model.tapActions(),
            hush = model::hush,
        ),
    )
    if (row == null) return
    val can = around.online && model.busy == null
    when (sheet) {
        // The words in force may have changed under an open sheet. It was opened for those that were looked at.
        CouncilSheet.OwnWords -> OwnWordsSheet(start, can && looked == row.revision, { sheet = null }) { reword(row, it) }
        CouncilSheet.Reject -> RejectSheet(row, can && looked == row.revision, { sheet = null }) { model.act(it) }
        CouncilSheet.Reopen -> ReopenSheet(row, can, { sheet = null }) { model.act(it) }
        else -> Unit
    }
}

@Composable
private fun PlanPage(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, route: CouncilPlanRoute, around: Around) {
    val model = councilModel(container, route.council, route.branch)
    val council by model.view.collectAsStateWithLifecycle()
    val taps by model.taps.collectAsStateWithLifecycle()
    TellOpenCouncil(container, route.council)
    val plan = council.valueOrNull()?.plan?.hash
    var looked by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(plan) { if (looked == null) looked = plan }
    PlanScreen(
        PlanView(around, council, looked, taps.filter { CouncilDo.name(it.what) == "approve" }, model.busy != null, model.said),
        PlanActions(
            act = { model.act(it) },
            lookedAt = { looked = it },
            openDecision = { nav.from(entry) { nav.navigate(CouncilDecisionRoute(route.council, route.branch, it)) } },
            back = around.back,
            taps = model.tapActions(),
            hush = model::hush,
        ),
    )
}

/** While one of its pages is in view, nothing rings for this Council. */
@Composable
private fun TellOpenCouncil(container: AppContainer, council: String) {
    val notices = remember(container) { container.notices.councils }
    LifecycleStartEffect(council) {
        notices.open(council)
        onStopOrDispose { notices.left(council) }
    }
}
