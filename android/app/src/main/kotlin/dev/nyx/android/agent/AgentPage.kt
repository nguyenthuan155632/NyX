package dev.nyx.android.agent

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.ask.AskActions
import dev.nyx.android.agent.ask.AskPanel
import dev.nyx.android.agent.ask.DockShape
import dev.nyx.android.agent.commands.CommandBook
import dev.nyx.android.agent.commands.CommandsOver
import dev.nyx.android.agent.commands.rememberCommandOffer
import dev.nyx.android.agent.pictures.NoPictures
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.sub.TeamBar
import dev.nyx.android.agent.sub.TeamCount
import dev.nyx.android.agent.sub.TeamLook
import dev.nyx.android.agent.sub.TeamSheet
import dev.nyx.android.agent.sub.teamOf
import dev.nyx.android.attach.AttachFieldSheet
import dev.nyx.android.attach.Attaching
import dev.nyx.android.attach.Echo
import dev.nyx.android.attach.NoteActions
import dev.nyx.android.attach.OnPicture
import dev.nyx.android.attach.SessionRow
import dev.nyx.android.attach.dropsPictures
import dev.nyx.android.attach.rememberAttachField
import dev.nyx.android.attach.rememberDraft
import dev.nyx.android.design.LowBelow
import dev.nyx.android.design.Space
import dev.nyx.android.design.WideFrom
import dev.nyx.android.design.dragEnds
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.design.restsHere
import dev.nyx.android.diff.joined
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Unsent
import dev.nyx.android.voice.VoiceSheet
import dev.nyx.android.words.rememberWords

/** One agent as the page shows it. [place] is the title of its tab. */
data class AgentView(
    val name: String,
    val place: String?,
    val folder: String?,
    val status: AgentStatus,
    val items: List<AgentItem>,
    val ask: AgentAsk?,
    /** A reply that did not get through. */
    val unsent: Unsent? = null,
    /** Unix seconds when its state began. */
    val since: Long? = null,
    val now: Long = System.currentTimeMillis() / 1000,
    /** What is before the first item is on its way. */
    val readingOlder: Boolean = false,
    /** What it runs with. */
    val info: AgentInfo? = null,
    /** How many subagents of it work now. */
    val agentsRunning: Int = 0,
    /** Its pane is no longer there. What was said can still be read. */
    val closed: Boolean = false,
    /** It waits for something that only its terminal shows. */
    val dialog: Boolean = false,
) {
    /** The tab says which session this is, where it has a name. */
    val titled: Boolean get() = !place.isNullOrBlank()

    /** What stands over it: the name of its tab, else the program. */
    val title: String get() = place?.takeIf { it.isNotBlank() } ?: name
}

class AgentActions(
    val back: () -> Unit,
    val openTerminal: () -> Unit,
    /** `sent` hears what becomes of it. */
    val reply: (text: String, sent: Sent?) -> Unit,
    val approve: (ask: String) -> Unit,
    val deny: (ask: String) -> Unit,
    val choose: (ask: String, index: Int) -> Unit,
    val detail: (id: String) -> Unit,
    val restart: () -> Unit,
    val retry: () -> Unit,
    /** The same for a command that opens a menu in the terminal. The page is left for it when it `leaves`. */
    val replyForMenu: (text: String, leaves: Boolean, sent: Sent?) -> Unit = { text, _, sent -> reply(text, sent) },
    val takeUnsent: () -> Unit = {},
    /** Reads what is before the first item. */
    val older: () -> Unit = {},
    /** To the conversation of the subagent that this step started. */
    val openSub: (AgentItem.Step) -> Unit = {},
    /** To a picture of what the agent works on. */
    val look: (() -> Unit)? = null,
    /** The same on a screen that is wide enough to show it beside the conversation. */
    val lookBeside: (() -> Unit)? = look,
)

/** Starts another agent like this one, in a tab of its own. It is [starting] until there is something to go to. */
class NewSession(val starting: Boolean, val start: () -> Unit)

/** Hears whether the agent has a text, or why it has not. */
class Sent(val done: () -> Unit, val failed: (Unsent) -> Unit)

/** What is below the conversation, or beside it. */
internal sealed interface Dock {
    data class Answers(val ask: AgentAsk) : Dock
    data object Field : Dock
}

/** From this width on, the conversation and the terminal stand beside each other. */
internal val BothFrom = 840.dp

/**
 * The conversation with an agent. [terminal] is the terminal of the same pane, shown beside it on a screen that
 * is wide enough; without one, such a screen shows only the conversation.
 */
@Composable
fun AgentPage(
    view: AgentView,
    bottom: Dp,
    actions: AgentActions,
    modifier: Modifier = Modifier,
    onHoldTitle: (() -> Unit)? = null,
    terminal: (@Composable () -> Unit)? = null,
    /** Takes the place of the terminal, with a bar of its own. */
    insteadOfTerminal: (@Composable () -> Unit)? = null,
    pictures: Pictures = NoPictures,
    attaching: Attaching? = null,
    commands: CommandBook? = null,
    /** Null when the Mac cannot. */
    newSession: NewSession? = null,
) {
    BoxWithConstraints(modifier.fillMaxSize()) {
        val low = maxHeight < LowBelow && maxWidth >= WideFrom
        val both = terminal != null && maxWidth >= BothFrom && !low
        val shape = if (low) DockShape.Beside(bottom) else DockShape.Below(bottom, maxHeight * 0.75f)
        // The chat keeps its place, and with it what is open there, when the page gets wider or narrower.
        Row(Modifier.fillMaxSize()) {
            Chat(view, pictures, shape, bottom, actions, attaching, newSession, commands, switch = !both, Modifier.weight(1f).fillMaxHeight(), onHoldTitle)
            if (both) TerminalBeside(titled = insteadOfTerminal == null, insteadOfTerminal ?: terminal)
        }
    }
}

@Composable
private fun Chat(
    told: AgentView,
    macPictures: Pictures,
    shape: DockShape,
    bottom: Dp,
    actions: AgentActions,
    attaching: Attaching?,
    newSession: NewSession?,
    commands: CommandBook?,
    switch: Boolean,
    modifier: Modifier,
    onHoldTitle: (() -> Unit)?,
) {
    val echoed = rememberEchoed(attaching?.outgoing, told, macPictures)
    val pictures = echoed.pictures
    val view = remember(told, echoed) { if (echoed.items === told.items) told else told.copy(items = echoed.items) }
    val ask = view.ask.takeUnless { view.closed }
    val online = view.status !is AgentStatus.ReadOnly
    val draft = rememberDraft(attaching?.outgoing)
    val attach = rememberAttachField(attaching)
    val typing = rememberTyping()
    var speaking by remember { mutableStateOf(false) }
    // Holds until the agent asks something else, so that the answers do not come back while a reply is on its way.
    // It is kept by the ask, which is not known for a moment after the app or the connection came back.
    var writingTo by rememberSaveable { mutableStateOf<String?>(null) }
    val writing = ask != null && writingTo == ask.id
    // That tap is one in the field already, as far as the person can see.
    var begins by remember { mutableStateOf(false) }
    // It was for that question, and not for whatever brings the field later.
    LaunchedEffect(ask?.id) { begins = false }
    val brought = attaching?.outgoing?.brought == true && view.status != AgentStatus.Loading
    LaunchedEffect(brought) {
        if (!brought) return@LaunchedEffect
        // The answers would cover it.
        writingTo = ask?.id
        attaching?.outgoing?.seen()
    }
    // How often something was sent from here.
    var said by remember { mutableIntStateOf(0) }

    LaunchedEffect(view.unsent) {
        val unsent = view.unsent ?: return@LaunchedEffect
        // What was written meanwhile stays, below it.
        val outgoing = attaching?.outgoing
        if (outgoing != null) outgoing.giveBack(unsent) else draft.text = below(unsent.text, draft.text)
        actions.takeUnsent()
    }
    // No text reaches an agent with a dialog open: the Mac refuses it.
    val takes = !view.closed && !view.dialog && view.status.takesReplies()
    // What is typed while the agent asks is the answer.
    val offer = rememberCommandOffer(commands.takeIf { ask == null && takes }, draft)

    /** With what was picked, or as before when there is nothing. */
    fun send(text: String): Boolean {
        val outgoing = attach?.outgoing?.takeIf { it.free.isNotEmpty() }
        // A second tap before the field is drawn empty.
        if (outgoing == null && text.isBlank()) return false
        said++
        if (outgoing != null) {
            outgoing.send(asks = ask != null)
            return false
        }
        attaching?.outgoing?.settled()
        val way = attaching?.outgoing
        fun unseen(): Sent? {
            val echoes = way?.echoes ?: return null
            val number = echoes.sends(text)
            return Sent({ echoes.heard(number) }) {
                echoes.heard(number)
                way.giveBack(it)
            }
        }
        when {
            offer.opensMenu(text) -> actions.replyForMenu(text, switch, unseen())
            // An answer to what is asked is not shown before the agent has it.
            ask != null || way == null -> actions.reply(text, unseen())
            else -> {
                val echo = way.echoes.add(text)
                actions.reply(text, Sent({ way.echoes.change(echo, Echo.State.Sent) }) { way.giveBack(it, echo) })
            }
        }
        return true
    }
    BackHandler(enabled = writing) { writingTo = null }

    val dock = when {
        ask != null && !writing -> Dock.Answers(ask)
        else -> Dock.Field
    }
    val asking = ask?.agent?.item
    val team = remember(view.items, asking) { teamOf(view.items, asking) }
    val count = remember(team, view.agentsRunning, view.closed) { TeamCount.of(team.map { it.agent }, view.agentsRunning, view.closed) }
    var showsTeam by rememberSaveable { mutableStateOf(false) }
    // The step that started a subagent, to scroll to.
    var jump by remember { mutableStateOf<String?>(null) }
    // Whether the row of those that work is in view: then nothing over the field has to say the same.
    var teamSeen by remember { mutableStateOf(true) }
    var showsInfo by rememberSaveable { mutableStateOf(false) }
    val top: @Composable () -> Unit = {
        AgentTopBar(
            name = view.title,
            status = if (view.closed) {
                StatusLine(stringResource(R.string.agent_closed), StatusTone.Quiet)
            } else if (view.info?.shortLine(rememberWords()) != null) {
                shortStatusLine(view.status, rememberWords())
            } else {
                statusLine(view.status, view.place.takeUnless { view.titled }, rememberWords(), view.since, view.now)
            },
            side = AgentSide.Chat,
            onBack = actions.back.takeIf { switch },
            onSwitch = if (switch && !view.closed) ({ actions.openTerminal() }) else null,
            onHoldTitle = onHoldTitle,
            info = view.info,
            onInfo = { showsInfo = true },
            onLook = (if (switch) actions.look else actions.lookBeside).takeUnless { view.closed },
            team = if (count.all > 0) TeamAction(count, live = online) { showsTeam = true } else null,
        )
    }
    // What is not as usual, under the bar. Where the terminal stands beside, it is in view already.
    val banner: @Composable () -> Unit = {
        if (!online) OfflineBanner(actions.retry) else if (view.dialog && !view.closed) DialogBanner(actions.openTerminal.takeIf { switch })
    }
    val opened = rememberOpened(actions.openSub)
    val toAnswers by rememberUpdatedState { writingTo = null }
    val onQuestion = remember { { toAnswers() } }
    val conversation: @Composable (covered: () -> Dp, Modifier) -> Unit = { covered, place ->
        Middle(
            view,
            online,
            dock,
            covered,
            actions,
            pictures,
            opened.taps,
            onQuestion,
            place.dragEnds(typing),
            asking,
            jump,
            { jump = null },
            EchoLook(echoed.states, said) { attaching?.outgoing?.takeBack(it) },
        ) { teamSeen = it }
    }
    val below: @Composable (Dock) -> Unit = { shown ->
        when (shown) {
            is Dock.Answers -> AskPanel(
                view.name,
                shown.ask,
                online,
                shape,
                AskActions(actions.approve, actions.deny, actions.choose, replyInstead = { writingTo = shown.ask.id; begins = true }),
            )
            Dock.Field -> {
                ReplyBar(
                    text = draft.text,
                    onChange = { draft.text = it },
                    hint = if (view.status == AgentStatus.Ready) stringResource(R.string.agent_ask, view.name) else stringResource(R.string.agent_reply_to, view.name),
                    enabled = takes,
                    typing = typing,
                    bottom = bottom,
                    onSpeak = { speaking = true },
                    onSend = {
                        if (send(draft.text.trim())) draft.text = ""
                    },
                    onAnswers = if (ask != null) ({ writingTo = null }) else null,
                    attach = attach,
                    newSession = newSession,
                    offer = offer,
                    overShown = !teamSeen || view.items.isEmpty(),
                    over = if (online && count.working > 0) ({ TeamBar(count.working, asking != null, { typing.putAway(); showsTeam = true }, it) }) else null,
                    noteActions = NoteActions(
                        again = { attach?.outgoing?.again() },
                        openTerminal = actions.openTerminal,
                        sendAfterAnswer = {
                            attach?.outgoing?.sendAfterAnswer()
                            writingTo = null
                        },
                        stop = { attach?.outgoing?.stop() },
                        takeLeft = { attach?.outgoing?.takeLeft() },
                        knowsGone = { attach?.outgoing?.knowsGone() },
                    ),
                )
                LaunchedEffect(begins) {
                    if (begins) typing.begin()
                    begins = false
                }
            }
        }
    }

    AttachFieldSheet(
        attach,
        newSession?.let {
            val note = if (it.starting) stringResource(R.string.new_session_starting) else sessionLike(view.info, view.folder, rememberWords())
            SessionRow(note, if (it.starting) null else it.start)
        },
    )
    if (showsInfo && view.info != null) InfoSheet(view.name, view.info) { showsInfo = false }
    // With a new conversation all of them are gone, and the sheet does not come up again with the next one.
    LaunchedEffect(count.all == 0, view.items.isEmpty()) { if (count.all == 0 && view.items.isNotEmpty()) showsTeam = false }
    if (showsTeam && count.all > 0) {
        TeamSheet(team, count, TeamLook(view.now, online, view.closed, asking), actions.openSub, { jump = it.id }) { showsTeam = false }
    }
    OpenedOverPage(opened, view.items, pictures, online, actions.detail)
    // Into the field, to be read over: only the person sends it.
    if (speaking) VoiceSheet({ draft.text = joined(draft.text, it) }, { speaking = false })

    val page = modifier.restsHere(typing)
    if (shape is DockShape.Beside && dock != Dock.Field) {
        Row(page) {
            Column(Modifier.weight(1f)) {
                top()
                banner()
                conversation({ bottom }, Modifier.weight(1f))
            }
            Box(Modifier.width(420.dp).fillMaxHeight()) { DockContent(dock, below) }
        }
    } else {
        val dropped: OnPicture = { uri, letGo ->
            attach?.onPicture?.invoke(uri, letGo) ?: letGo()
            // The answers would cover it.
            writingTo = ask?.id
        }
        Column(page.dropsPictures(dropped.takeIf { attach?.takes == true && online && !view.closed && !view.dialog })) {
            top()
            banner()
            // The conversation goes on under what floats over its end.
            Box(Modifier.weight(1f)) {
                var height by remember { mutableIntStateOf(0) }
                val density = LocalDensity.current
                val covered = remember(density) { { with(density) { height.toDp() } } }
                conversation(covered, Modifier.fillMaxSize())
                Box(Modifier.align(Alignment.BottomCenter).onSizeChanged { height = it.height }) { DockContent(dock, below) }
                // It lies over the conversation, which does not move for it.
                if (dock == Dock.Field) CommandsOver(offer, Modifier.align(Alignment.BottomCenter).padding(bottom = covered()))
            }
        }
    }
}

/** Two texts, one below the other. */
private fun below(first: String, second: String) = listOf(first, second).filter { it.isNotBlank() }.joinToString("\n")

/** A new panel rises from below; the conversation makes room for it at once. */
@Composable
private fun DockContent(dock: Dock, content: @Composable (Dock) -> Unit) = AnimatedContent(
    targetState = dock,
    transitionSpec = {
        val enter = slideInVertically(tween(260)) { it / 2 } + fadeIn(tween(160))
        (enter togetherWith fadeOut(tween(90))) using SizeTransform(clip = false) { _, _ -> snap() }
    },
    contentKey = { if (it is Dock.Answers) it.ask.id else it },
    label = "dock",
) { content(it) }

@Composable
private fun Middle(
    view: AgentView,
    online: Boolean,
    dock: Dock,
    covered: () -> Dp,
    actions: AgentActions,
    pictures: Pictures,
    taps: ConversationTaps,
    onQuestion: () -> Unit,
    modifier: Modifier,
    asking: String?,
    jump: String?,
    onJumped: () -> Unit,
    echoes: EchoLook,
    onTeamSeen: (Boolean) -> Unit,
) {
    val status = view.status
    val last = if (status is AgentStatus.ReadOnly) status.last else status
    if (view.items.isNotEmpty()) {
        return ConversationList(
            agent = view.name,
            items = view.items,
            working = (status as? AgentStatus.Working).takeUnless { view.closed },
            online = online,
            pictures = pictures,
            bottom = covered,
            end = ConversationEnd(
                question = view.ask?.question?.takeIf { dock !is Dock.Answers && !view.closed },
                onQuestion = onQuestion,
                stopped = (status as? AgentStatus.Stopped).takeUnless { view.closed },
                closed = view.closed,
                onTerminal = actions.openTerminal,
                onRestart = actions.restart,
            ),
            taps = taps,
            onOlder = actions.older,
            readingOlder = view.readingOlder,
            modifier = modifier.alpha(if (online) 1f else 0.6f),
            now = view.now,
            asking = asking,
            jump = jump,
            onJumped = onJumped,
            echoes = echoes,
            onTeamSeen = onTeamSeen,
        )
    }
    val aside = modifier.padding(bottom = covered())
    if (view.closed) return Column(aside.padding(Space.s20)) { ClosedCard(view.name) }
    when (last) {
        null, AgentStatus.Loading -> ReadingSkeleton(aside)
        AgentStatus.Unavailable -> NoConversation(view.name, actions.openTerminal, aside)
        else -> NothingAsked(view.name, view.folder, aside)
    }
}

/** Whether what is typed now would reach the agent. */
internal fun AgentStatus.takesReplies(): Boolean = when (this) {
    AgentStatus.Ready, AgentStatus.Waiting, AgentStatus.Finished, is AgentStatus.Working -> true
    AgentStatus.Loading, AgentStatus.Unavailable, is AgentStatus.Stopped, is AgentStatus.ReadOnly -> false
}
