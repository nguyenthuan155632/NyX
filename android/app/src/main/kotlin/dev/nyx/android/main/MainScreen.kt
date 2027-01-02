package dev.nyx.android.main

import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavDestination
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import dev.nyx.android.AppContainer
import dev.nyx.android.R
import dev.nyx.android.agent.AgentScreen
import dev.nyx.android.agent.NewSession
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.agent.sub.SubAgentScreen
import dev.nyx.android.attach.Attaching
import dev.nyx.android.changes.ChangesModel
import dev.nyx.android.changes.ChangesScreen
import dev.nyx.android.council.CouncilEntries
import dev.nyx.android.council.CouncilRoute
import dev.nyx.android.council.councilPages
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.LowRailWidth
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.RailWidth
import dev.nyx.android.design.WindowShape
import dev.nyx.android.design.windowShape
import dev.nyx.android.findings.FindingsModel
import dev.nyx.android.findings.FindingsScreen
import dev.nyx.android.findings.PageActions
import dev.nyx.android.findings.findingsLeft
import dev.nyx.android.home.HomeActions
import dev.nyx.android.home.NotAnswering
import dev.nyx.android.home.UnlessEditor
import dev.nyx.android.home.WorkspaceScreen
import dev.nyx.android.home.tabs.TabsModel
import dev.nyx.android.home.tabs.tabsHost
import dev.nyx.android.home.wide.DetailSlots
import dev.nyx.android.home.wide.OpenPane
import dev.nyx.android.home.wide.PaneStateCard
import dev.nyx.android.link.Feature
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.Pane
import dev.nyx.android.link.pane
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.look.LookEntry
import dev.nyx.android.look.LookListRoute
import dev.nyx.android.look.LookScreen
import dev.nyx.android.look.Looks
import dev.nyx.android.look.NotesRoute
import dev.nyx.android.look.lookFrom
import dev.nyx.android.look.lookPages
import dev.nyx.android.look.toLook
import dev.nyx.android.notify.FollowNotices
import dev.nyx.android.notify.OpenRequest
import dev.nyx.android.notify.TellOpenPane
import dev.nyx.android.pair.openTailscale
import dev.nyx.android.projects.projectsModel
import dev.nyx.android.settings.settingsPages
import dev.nyx.android.terminal.Around
import dev.nyx.android.terminal.TerminalAt
import dev.nyx.android.terminal.TerminalScreen
import dev.nyx.android.terminal.Terminals
import dev.nyx.android.usage.UsageRoute
import dev.nyx.android.usage.usagePage
import dev.nyx.android.words.waitingPanes

/** Everything after pairing. [online] is false while the link is down and the last workspace is still shown. */
@Composable
fun MainScreen(container: AppContainer, macName: String, online: Boolean) {
    val link = container.link
    val nav = rememberNavController()
    val state by link.state.collectAsStateWithLifecycle()
    val workspace by link.workspace.collectAsStateWithLifecycle()
    val current = nav.currentBackStackEntryAsState().value?.destination

    // A Mac that was not asked yet may have everything: the pages say themselves that they wait for it.
    val features by link.features.collectAsStateWithLifecycle()
    fun has(feature: Feature) = features?.contains(feature) != false
    val sample by link.sample.collectAsStateWithLifecycle()
    val sampling = sample != null
    val terminals = remember(container, sampling) { Terminals(link, container.terminals, container.settings, container.outbox, container.shots) }
    val context = LocalContext.current
    val councils = if (features?.contains(Feature.Council) == true) remember(sampling) { container.council.councils }.collectAsStateWithLifecycle().value.valueOrNull() else null
    val reviews by remember(sampling) { container.findings.reviews }.collectAsStateWithLifecycle()
    val looks = remember(container, sampling) { Looks(link, container.look, container.settings) }
    val notes by remember(sampling) { container.look.notes }.collectAsStateWithLifecycle()
    val notePictures = remember(sampling) {
        val look = container.look
        PictureStore { note, _, side -> look.notePicture(note.toLong(), side) }
    }
    fun lookFrom(window: Long, tab: Long): (() -> Unit)? =
        if (has(Feature.Look)) ({ nav.toLook(workspace.lookFrom(window, tab)) }) else null
    // The destinations whose page has the screen for itself just now.
    val filled = remember { mutableStateMapOf<Destination, Boolean>() }
    fun actions(destination: Destination) = PageActions(
        retry = link::retry,
        leave = { nav.select(Destination.Workspace) },
        fillScreen = { filled[destination] = it },
    )

    MainFrame(
        // Null on the terminal, which has the screen for itself.
        selected = Destination.entries.find { current.isAt(it) && filled[it] != true },
        waiting = workspace?.waitingPanes().orEmpty().size,
        onSelect = nav::select,
        findings = if (has(Feature.Findings)) findingsLeft(reviews.valueOrNull().orEmpty()) else 0,
        notice = if ((state as? LinkState.Connected)?.answering == false) ({ NotAnswering() }) else null,
    ) { bottom ->
        NavHost(
            nav,
            startDestination = WorkspaceRoute,
            enterTransition = { fadeIn(tween(180)) },
            exitTransition = { fadeOut(tween(120)) },
        ) {
            composable<WorkspaceRoute> { entry ->
                val go: (() -> Unit) -> Unit = { nav.from(entry, it) }
                val asked = viewModel(key = "tabs $sampling") {
                    TabsModel({ container.tabs }, container.words, { link.run.value.word }, container::hint, createSavedStateHandle())
                }
                val run by link.run.collectAsStateWithLifecycle()
                val tabs = tabsHost(
                    asked,
                    container.tabs,
                    container.newSessions,
                    container.settings,
                    workspace,
                    run.word,
                    online,
                    startsSessions = features?.contains(Feature.NewTabs) == true,
                    hasMenu = features?.contains(Feature.TabMenu) == true,
                    newTab = link::newTab,
                    projects = projectsModel(container, sampling).takeIf { features?.contains(Feature.Workspaces) == true },
                )
                WorkspaceScreen(
                    macName = macName,
                    online = online,
                    workspace = workspace,
                    now = currentTime(workspace),
                    bottom = bottom,
                    actions = HomeActions(
                        openTerminal = { window, tab, pane -> go { nav.navigate(TerminalRoute(window, tab, pane)) } },
                        newTab = link::newTab,
                        retry = link::retry,
                        openSettings = { nav.select(Destination.Settings) },
                        openAgent = { window, tab, pane -> go { nav.toAgent(window, tab, pane, ::has) } },
                        pairAgain = link::pairAgain,
                        openTailscale = context::openTailscale,
                        answers = container.asks::answers,
                        openPage = { nav.toLook(LookTarget(LookTarget.Kind.Pane, it)) },
                        newSession = tabs.newSession,
                        tabMenu = tabs.menu,
                        openUsage = { go { nav.navigate(UsageRoute) } }.takeIf { features?.contains(Feature.Usage) == true },
                    ),
                    lastSeen = (state as? LinkState.Reconnecting)?.lastSeen,
                    mismatch = state as? LinkState.VersionMismatch,
                    tailscaleOff = (state as? LinkState.Reconnecting)?.tailscaleOff == true,
                    notKnown = state is LinkState.NotKnown,
                    connecting = (state as? LinkState.Reconnecting)?.tried == false,
                    look = LookEntry({ go { nav.navigate(LookListRoute) } }, { go { nav.navigate(NotesRoute()) } }, notes.firstOrNull(), notePictures),
                    councils = councils?.let { all ->
                        CouncilEntries(all) { go { nav.navigate(CouncilRoute(it.id, it.need?.branch)) { launchSingleTop = true } } }
                    },
                    slots = DetailSlots(
                        single = { open ->
                            if (open.pane.isKept) {
                                KeptPane(bottom)
                            } else if (open.pane.kind == Pane.Kind.Web) {
                                PageBeside(open, looks, has(Feature.Look), bottom)
                            } else if (has(Feature.Terminals)) HomeTerminal(open, terminals, Around.Beside) else NoTerminalYet(bottom)
                        },
                        inSplit = { open ->
                            if (open.pane.isKept) {
                                PaneStateCard(open.pane)
                            } else if (has(Feature.Look) && open.active && open.pane.kind == Pane.Kind.Web) {
                                PageBeside(open, looks, true, 0.dp)
                            } else if (has(Feature.Terminals) && open.active) {
                                HomeTerminal(open, terminals, Around.Card)
                            } else {
                                PaneStateCard(open.pane)
                            }
                        },
                        menu = { open ->
                            if (open.pane.isKept) return@DetailSlots
                            if (open.pane.kind == Pane.Kind.Web) {
                                if (has(Feature.Look)) ToPage(open, nav)
                            } else {
                                if (has(Feature.Look)) {
                                    GlyphButton(Glyphs.Read, stringResource(R.string.look_from_here), { nav.toLook(workspace.lookFrom(open.window, open.tab.id)) })
                                }
                                if (has(Feature.Terminals)) ToTerminal(open, nav)
                            }
                            ToConversation(open, nav)
                        },
                    ),
                )
            }
            composable<ChangesRoute> {
                if (!has(Feature.Git)) return@composable NotYet(Glyphs.Changes, R.string.main_changes_not_yet, bottom)
                val changes = viewModel(key = "changes $sampling") { ChangesModel(container.git, createSavedStateHandle()) }
                val found = viewModel(key = "findings $sampling") { FindingsModel(container.findings, createSavedStateHandle()) }
                val now = currentTime(reviews)
                ChangesScreen(changes, found, container.wraps, now, online, bottom, actions(Destination.Changes), has(Feature.Discard))
            }
            composable<FindingsRoute> {
                if (!has(Feature.Findings)) return@composable NotYet(Glyphs.Findings, R.string.main_findings_not_yet, bottom)
                val found = viewModel(key = "findings $sampling") { FindingsModel(container.findings, createSavedStateHandle()) }
                FindingsScreen(found, currentTime(reviews), online, bottom, actions(Destination.Findings))
            }
            composable<TerminalRoute> { entry ->
                val route = entry.toRoute<TerminalRoute>()
                var at by rememberSaveable(stateSaver = TerminalAt.Saver) {
                    mutableStateOf(TerminalAt(route.window, route.tab, route.pane))
                }
                TellOpenPane(container.notices, at.pane)
                val back = nav.backFrom(entry)
                if (!has(Feature.Terminals)) return@composable NoTerminalYet(workspace.pane(at.pane), bottom, back)
                workspace.pane(at.pane)?.takeIf { it.isKept }?.let { return@composable KeptPane(it, bottom, back) }
                TerminalScreen(
                    at = at,
                    terminals = terminals,
                    onGo = { at = it },
                    onBack = back,
                    onConversation = { nav.from(entry) { nav.otherSide(AgentRoute(at.window, at.tab, at.pane)) } }
                        .takeIf { has(Feature.Agents) },
                    onLook = lookFrom(at.window, at.tab),
                )
            }
            composable<AgentRoute> { entry ->
                val route = entry.toRoute<AgentRoute>()
                TellOpenPane(container.notices, route.pane)
                UnlessEditor(workspace, route.pane, bottom, onBack = nav.backFrom(entry)) {
                    if (!has(Feature.Agents)) {
                        return@UnlessEditor PlainAgentScreen(
                            workspace.pane(route.pane),
                            online,
                            bottom,
                            onBack = nav.backFrom(entry),
                            onAnswer = { link.answer(route.pane, it) },
                        )
                    }
                    workspace.pane(route.pane)?.takeIf { it.isKept }?.let {
                        return@UnlessEditor KeptPane(it, bottom, onBack = nav.backFrom(entry))
                    }
                    val outbox = container.outbox
                    val takesPictures = features?.contains(Feature.Uploads) == true
                    val takesFiles = link.limits.collectAsStateWithLifecycle().value.file != null
                    val inTerminal = stringResource(R.string.agent_command_choose)
                    val startsSessions = features?.contains(Feature.NewSessions) == true
                    val starting by container.newSessions.starting.collectAsStateWithLifecycle()
                    // The look in the place of the terminal, on a screen that shows both sides.
                    var beside by rememberSaveable { mutableStateOf(false) }
                    AgentScreen(
                        agents = container.agents,
                        workspace = workspace,
                        pane = route.pane,
                        bottom = bottom,
                        onBack = nav.backFrom(entry),
                        onTerminal = { nav.from(entry) { nav.otherSide(TerminalRoute(route.window, route.tab, route.pane)) } },
                        onRetry = link::retry,
                        terminal = {
                            TerminalScreen(
                                at = TerminalAt(route.window, route.tab, route.pane),
                                terminals = terminals,
                                onGo = {},
                                onBack = nav.backFrom(entry),
                                around = Around.Card,
                            )
                        },
                        insteadOfTerminal = if (beside) {
                            { LookScreen(looks, workspace.lookFrom(route.window, route.tab), bottom, onBack = null) }
                        } else {
                            null
                        },
                        onLook = lookFrom(route.window, route.tab),
                        onLookBeside = if (has(Feature.Look)) ({ beside = !beside }) else null,
                        attaching = remember(outbox, route.pane, takesPictures, takesFiles) {
                            Attaching(outbox.agent(route.pane), outbox, takesPictures, takesPictures && takesFiles)
                        },
                        newSession = remember(entry, startsSessions, route.pane in starting) {
                            NewSession(route.pane in starting) { nav.from(entry) { container.newSessions.start(route.pane) } }.takeIf { startsSessions }
                        },
                        onSub = { step -> nav.from(entry) { nav.navigate(SubAgentRoute(route.pane, step.id, step.agent?.name.orEmpty())) } },
                        onMenu = { leaves ->
                            nav.from(entry) {
                                container.hint(inTerminal)
                                if (leaves) nav.otherSide(TerminalRoute(route.window, route.tab, route.pane))
                            }
                        },
                    )
                }
            }
            composable<SubAgentRoute> { entry ->
                val route = entry.toRoute<SubAgentRoute>()
                TellOpenPane(container.notices, route.pane)
                UnlessEditor(workspace, route.pane, bottom, onBack = nav.backFrom(entry)) {
                    workspace.pane(route.pane)?.takeIf { it.isKept }?.let {
                        return@UnlessEditor KeptPane(it, bottom, onBack = nav.backFrom(entry))
                    }
                    SubAgentScreen(
                        agents = container.agents,
                        pane = route.pane,
                        parent = route.parent,
                        item = route.item,
                        name = route.name,
                        closed = workspace != null && workspace.pane(route.pane) == null,
                        bottom = bottom,
                        onBack = nav.backFrom(entry),
                        onRetry = link::retry,
                        onOpen = { step -> nav.from(entry) { nav.navigate(SubAgentRoute(route.pane, step.id, step.agent?.name.orEmpty(), route.item)) } },
                        onAnswer = { nav.from(entry) { nav.popBackStack<AgentRoute>(inclusive = false) } },
                    )
                }
            }
            settingsPages(nav, container, macName, bottom)
            usagePage(nav, container, macName, bottom, openSettings = { nav.select(Destination.Settings) })
            councilPages(nav, container, macName, bottom, openSettings = { nav.select(Destination.Settings) })
            lookPages(nav, container, looks, notePictures, bottom, has = { has(Feature.Look) }) { window, tab, pane ->
                if (pane.kind == Pane.Kind.Agent) nav.toAgent(window, tab, pane.id, ::has) else nav.navigate(TerminalRoute(window, tab, pane.id))
            }
        }
        FollowNewSessions(container.newSessions, nav)
        // After the graph is set: a notification can lead here before the first frame.
        FollowNotices(container.notices) { request ->
            when (request) {
                is OpenRequest.Agent -> nav.toAgent(request.window, request.tab, request.pane, ::has)
                is OpenRequest.Terminal -> nav.navigate(TerminalRoute(request.window, request.tab, request.pane)) {
                    launchSingleTop = true
                }
                is OpenRequest.Changes -> nav.select(Destination.Changes)
                is OpenRequest.Council -> nav.navigate(CouncilRoute(request.id, request.branch)) { launchSingleTop = true }
                is OpenRequest.Note -> nav.navigate(NotesRoute(request.id)) { launchSingleTop = true }
            }
        }
    }
}

/**
 * The destinations around the [content]: a bar below it, or a rail beside it when the window is wide. Without the bar
 * the content reaches the bottom edge and gets the height of the system bar there, to keep its last line clear. The ground
 * is that of the app, painted once: each more over the whole screen costs time in every frame.
 */
@Composable
fun MainFrame(
    selected: Destination?,
    waiting: Int,
    onSelect: (Destination) -> Unit,
    findings: Int = 0,
    /** Over every page. */
    notice: (@Composable () -> Unit)? = null,
    content: @Composable (bottom: Dp) -> Unit,
) {
    Box(Modifier.fillMaxSize()) {
        val shape = windowShape()
        val bar = selected != null && !shape.hasRail
        val system = WindowInsets.systemBars.union(WindowInsets.displayCutout)
        val bottom = if (bar) 0.dp else system.asPaddingValues().calculateBottomPadding()
        Row(Modifier.windowInsetsPadding(system.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
            if (shape.hasRail && selected != null) {
                val width = if (shape == WindowShape.Low) LowRailWidth else RailWidth
                DestinationRail(selected, waiting, onSelect, findings, width)
            }
            Column(Modifier.weight(1f)) {
                notice?.invoke()
                Box(Modifier.weight(1f)) { content(bottom) }
                if (bar) DestinationBar(selected, waiting, onSelect, findings)
            }
        }
    }
}

/** To its conversation. When the Mac sends only terminals, that is where the agent is. */
private fun NavHostController.toAgent(window: Long, tab: Long, pane: Long, has: (Feature) -> Boolean) {
    val terminal = !has(Feature.Agents) && has(Feature.Terminals)
    navigate(if (terminal) TerminalRoute(window, tab, pane) else AgentRoute(window, tab, pane)) { launchSingleTop = true }
}

/** Beside the tabs stands the terminal of an agent. This leads to its conversation. */
@Composable
private fun ToConversation(open: OpenPane, nav: NavHostController) {
    if (open.pane.kind != Pane.Kind.Agent) return
    NyxButton(
        stringResource(R.string.home_conversation),
        { nav.navigate(AgentRoute(open.window, open.tab.id, open.pane.id)) { launchSingleTop = true } },
        look = ButtonLook.Neutral,
        size = ButtonSize.Small,
    )
}

/** The terminal beside the tabs may be small. This gives it the screen. */
@Composable
private fun ToTerminal(open: OpenPane, nav: NavHostController) = NyxButton(
    stringResource(R.string.home_full_screen),
    { nav.navigate(TerminalRoute(open.window, open.tab.id, open.pane.id)) { launchSingleTop = true } },
    look = ButtonLook.Neutral,
    size = ButtonSize.Small,
)

/** The same for a web page. */
@Composable
private fun ToPage(open: OpenPane, nav: NavHostController) = NyxButton(
    stringResource(R.string.home_full_screen),
    { nav.toLook(LookTarget(LookTarget.Kind.Pane, open.pane.id)) },
    look = ButtonLook.Neutral,
    size = ButtonSize.Small,
)

/** The web page that is open beside the tabs. */
@Composable
private fun PageBeside(open: OpenPane, looks: Looks, has: Boolean, bottom: Dp) =
    if (has) {
        LookScreen(looks, LookTarget(LookTarget.Kind.Pane, open.pane.id), bottom, onBack = null)
    } else {
        NotYet(Glyphs.Read, R.string.look_not_yet, bottom)
    }

/** The terminal of the pane that is open beside the tabs. */
@Composable
private fun HomeTerminal(open: OpenPane, terminals: Terminals, around: Around) = TerminalScreen(
    at = TerminalAt(open.window, open.tab.id, open.pane.id),
    terminals = terminals,
    onGo = { open.choose(it.tab, it.pane) },
    onBack = {},
    around = around,
)

private fun NavDestination?.isAt(destination: Destination): Boolean =
    this?.hasRoute(destination.route::class) == true

private fun NavHostController.select(destination: Destination) = navigate(destination.route) {
    popUpTo(graph.findStartDestination().id) { saveState = true }
    launchSingleTop = true
    restoreState = true
}

/**
 * From the conversation of an agent to its terminal, or the other way. Going there and back does not pile up:
 * the side that was open before is the one that is shown again.
 */
private inline fun <reified T : Any> NavHostController.otherSide(route: T) {
    val before = previousBackStackEntry
    if (before?.destination?.hasRoute<T>() == true && before.toRoute<T>() == route) popBackStack() else navigate(route)
}
