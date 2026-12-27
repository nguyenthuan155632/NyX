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
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.agent.ask.AskActions
import dev.nyx.android.agent.ask.AskPanel
import dev.nyx.android.agent.ask.DockShape
import dev.nyx.android.agent.pictures.NoPictures
import dev.nyx.android.agent.pictures.Pictures
import dev.nyx.android.agent.voice.VoicePanel
import dev.nyx.android.agent.voice.VoiceSource
import dev.nyx.android.agent.voice.VoiceState
import dev.nyx.android.attach.AttachFieldSheet
import dev.nyx.android.attach.Attaching
import dev.nyx.android.attach.NoteActions
import dev.nyx.android.attach.OnPicture
import dev.nyx.android.attach.dropsPictures
import dev.nyx.android.attach.rememberAttachField
import dev.nyx.android.attach.rememberDraft
import dev.nyx.android.design.LowBelow
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.Space
import dev.nyx.android.design.WideFrom
import dev.nyx.android.design.dragEnds
import dev.nyx.android.design.rememberTyping
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.Unsent
import dev.nyx.android.voice.Microphone
import dev.nyx.android.voice.MicrophoneDenied
import dev.nyx.android.voice.rememberMicrophone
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
)

class AgentActions(
    val back: () -> Unit,
    val openTerminal: () -> Unit,
    val reply: (String) -> Unit,
    val approve: (ask: String) -> Unit,
    val deny: (ask: String) -> Unit,
    val choose: (ask: String, index: Int) -> Unit,
    val detail: (id: String) -> Unit,
    val restart: () -> Unit,
    val retry: () -> Unit,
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

/** What is below the conversation, or beside it. */
internal sealed interface Dock {
    data class Answers(val ask: AgentAsk) : Dock
    data object Field : Dock
    data object Voice : Dock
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
    voice: VoiceSource,
    bottom: Dp,
    actions: AgentActions,
    modifier: Modifier = Modifier,
    onHoldTitle: (() -> Unit)? = null,
    terminal: (@Composable () -> Unit)? = null,
    /** Takes the place of the terminal, with a bar of its own. */
    insteadOfTerminal: (@Composable () -> Unit)? = null,
    pictures: Pictures = NoPictures,
    attaching: Attaching? = null,
) {
    BoxWithConstraints(modifier.fillMaxSize()) {
        val low = maxHeight < LowBelow && maxWidth >= WideFrom
        val both = terminal != null && maxWidth >= BothFrom && !low
        val shape = if (low) DockShape.Beside(bottom) else DockShape.Below(bottom, maxHeight * 0.75f)
        // The chat keeps its place, and with it what is open there, when the page gets wider or narrower.
        Row(Modifier.fillMaxSize()) {
            Chat(view, voice, pictures, shape, bottom, actions, attaching, switch = !both, Modifier.weight(1f).fillMaxHeight(), onHoldTitle)
            if (both) TerminalBeside(titled = insteadOfTerminal == null, insteadOfTerminal ?: terminal)
        }
    }
}

@Composable
private fun Chat(
    view: AgentView,
    voice: VoiceSource,
    pictures: Pictures,
    shape: DockShape,
    bottom: Dp,
    actions: AgentActions,
    attaching: Attaching?,
    switch: Boolean,
    modifier: Modifier,
    onHoldTitle: (() -> Unit)?,
) {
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

    fun speak() {
        voice.start()
        speaking = true
    }
    LaunchedEffect(view.unsent) {
        val unsent = view.unsent ?: return@LaunchedEffect
        // What was written meanwhile stays, below it.
        draft.text = below(unsent.text, draft.text)
        unsent.unsure?.let { attaching?.outgoing?.doubt(it) }
        actions.takeUnsent()
    }
    /** With what was picked, or as before when there is nothing. */
    fun send(text: String): Boolean {
        val outgoing = attach?.outgoing?.takeIf { it.pictures.all.value.isNotEmpty() }
        // A second tap before the field is drawn empty.
        if (outgoing == null && text.isBlank()) return false
        if (outgoing != null) {
            outgoing.send(asks = ask != null)
            return false
        }
        attaching?.outgoing?.settled()
        actions.reply(text)
        return true
    }
    val microphone = rememberMicrophone()
    // Pressed, and the user has not allowed the microphone yet.
    var wantsToSpeak by remember { mutableStateOf(false) }
    LaunchedEffect(wantsToSpeak, microphone.access) {
        if (!wantsToSpeak || microphone.access != Microphone.Access.Granted) return@LaunchedEffect
        wantsToSpeak = false
        speak()
    }

    // The microphone never stays open behind another app.
    LifecycleStartEffect(voice) {
        onStopOrDispose {
            if (speaking) voice.stop()
            speaking = false
        }
    }
    fun stopSpeaking() {
        voice.stop()
        speaking = false
    }
    BackHandler(enabled = writing) { writingTo = null }
    BackHandler(enabled = speaking) { stopSpeaking() }

    val dock = when {
        speaking -> Dock.Voice
        ask != null && !writing -> Dock.Answers(ask)
        else -> Dock.Field
    }
    var showsInfo by rememberSaveable { mutableStateOf(false) }
    val top: @Composable () -> Unit = {
        AgentTopBar(
            name = view.name,
            status = if (view.closed) {
                StatusLine(stringResource(R.string.agent_closed), StatusTone.Quiet)
            } else {
                statusLine(view.status, view.place, rememberWords(), view.since, view.now, view.agentsRunning)
            },
            side = AgentSide.Chat,
            onBack = actions.back.takeIf { switch },
            onSwitch = if (switch && !view.closed) ({ actions.openTerminal() }) else null,
            onHoldTitle = onHoldTitle,
            info = view.info,
            onInfo = { showsInfo = true },
            onLook = (if (switch) actions.look else actions.lookBeside).takeUnless { view.closed },
        )
    }
    val opened = rememberOpened(actions.openSub)
    val toAnswers by rememberUpdatedState {
        stopSpeaking()
        writingTo = null
    }
    val onQuestion = remember { { toAnswers() } }
    val conversation: @Composable (covered: () -> Dp, Modifier) -> Unit = { covered, place ->
        Middle(view, online, dock, covered, actions, pictures, opened.taps, onQuestion, place.dragEnds(typing))
    }
    val below: @Composable (Dock) -> Unit = { shown ->
        when (shown) {
            is Dock.Answers -> AskPanel(
                view.name,
                shown.ask,
                online,
                shape,
                AskActions(actions.approve, actions.deny, actions.choose, replyInstead = { writingTo = shown.ask.id }),
            )
            Dock.Voice -> {
                val listening by voice.listening.collectAsStateWithLifecycle()
                val transcript by voice.transcript.collectAsStateWithLifecycle()
                val level by voice.level.collectAsStateWithLifecycle()
                val problem by voice.problem.collectAsStateWithLifecycle()
                VoicePanel(
                    VoiceState(listening, transcript, level, voice.language, problem),
                    canSend = online,
                    shape = shape,
                    onAgain = voice::start,
                    onCancel = ::stopSpeaking,
                    onSend = {
                        val said = transcript.trim()
                        // With pictures it all goes at once, also what was typed before.
                        if (attach?.outgoing?.pictures?.all?.value.isNullOrEmpty()) {
                            send(said)
                        } else {
                            draft.text = below(draft.text, said)
                            send(draft.text)
                        }
                        stopSpeaking()
                    },
                )
            }
            Dock.Field -> ReplyBar(
                text = draft.text,
                onChange = { draft.text = it },
                hint = if (view.status == AgentStatus.Ready) stringResource(R.string.agent_ask, view.name) else stringResource(R.string.agent_reply_to, view.name),
                enabled = !view.closed && view.status.takesReplies(),
                typing = typing,
                bottom = bottom,
                onSpeak = {
                    if (voice.needsMicrophone && microphone.access != Microphone.Access.Granted) {
                        wantsToSpeak = true
                        if (microphone.access == Microphone.Access.Unknown) microphone.ask()
                    } else {
                        speak()
                    }
                },
                onSend = {
                    if (send(draft.text.trim())) draft.text = ""
                },
                onAnswers = if (ask != null) ({ writingTo = null }) else null,
                attach = attach,
                noteActions = NoteActions(
                    again = { attach?.outgoing?.again() },
                    openTerminal = actions.openTerminal,
                    sendAfterAnswer = {
                        attach?.outgoing?.sendAfterAnswer()
                        writingTo = null
                    },
                    stop = { attach?.outgoing?.stop() },
                    takeLeft = { attach?.outgoing?.takeLeft() },
                ),
            )
        }
    }

    AttachFieldSheet(attach)
    if (showsInfo && view.info != null) InfoSheet(view.name, view.info) { showsInfo = false }
    OpenedOverPage(opened, view.items, pictures, online, actions.detail)
    if (wantsToSpeak && microphone.access == Microphone.Access.Denied) {
        NyxSheet(onDismiss = { wantsToSpeak = false }, dims = false) { close ->
            MicrophoneDenied(onCancel = { close {} }, onAllow = microphone::askAgain)
        }
    }

    if (shape is DockShape.Beside && dock != Dock.Field) {
        Row(modifier) {
            Column(Modifier.weight(1f)) {
                top()
                if (!online) OfflineBanner(actions.retry)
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
        Column(modifier.dropsPictures(dropped.takeIf { attach?.takes == true && online && !view.closed })) {
            top()
            if (!online) OfflineBanner(actions.retry)
            // The conversation goes on under what floats over its end.
            Box(Modifier.weight(1f)) {
                var height by remember { mutableIntStateOf(0) }
                val density = LocalDensity.current
                val covered = remember(density) { { with(density) { height.toDp() } } }
                conversation(covered, Modifier.fillMaxSize())
                Box(Modifier.align(Alignment.BottomCenter).onSizeChanged { height = it.height }) { DockContent(dock, below) }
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
