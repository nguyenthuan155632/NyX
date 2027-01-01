package dev.nyx.android.link.fake

import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.Unsent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.plus

/** Plays the conversation of the designs. [show] jumps to any part of it, for the debug menu. */
class FakeAgentSession(
    scope: CoroutineScope,
    private val first: Scene,
    private val linkState: StateFlow<LinkState>,
    private val onAnswer: (String) -> Unit = {},
    private val onClosed: () -> Unit = {},
    private val now: () -> Long,
    private val commands: List<AgentCommand> = SampleCommands.all,
) : AgentSession {
    private val scope = scope + SupervisorJob(scope.coroutineContext[Job])

    private val doing = MutableStateFlow<AgentStatus>(AgentStatus.Loading)
    override val status: StateFlow<AgentStatus> = combine(doing, linkState, ::seenThrough)
        .stateIn(this.scope, SharingStarted.Eagerly, seenThrough(doing.value, linkState.value))

    private val _items = MutableStateFlow<List<AgentItem>>(emptyList())
    override val items: StateFlow<List<AgentItem>> = _items.asStateFlow()

    private val _ask = MutableStateFlow<AgentAsk?>(null)
    override val ask: StateFlow<AgentAsk?> = _ask.asStateFlow()

    private val _info = MutableStateFlow<AgentInfo?>(null)
    override val info: StateFlow<AgentInfo?> = _info.asStateFlow()

    private val _agentsRunning = MutableStateFlow(0)
    override val agentsRunning: StateFlow<Int> = _agentsRunning.asStateFlow()

    /** What the agent does next. A new answer replaces it. */
    private var play: Job? = null
    private var nextId = 1

    /** How many have it open. The last one to close it ends the play. */
    var readers = 0

    private val online get() = linkState.value is LinkState.Connected

    enum class Scene(val label: String) {
        Working("Working"),
        AsksPermission("Asks permission"),
        AsksRisky("Asks for something risky"),
        AsksToChoose("Asks to choose"),
        DialogOpen("A dialog is open in the terminal"),
        Finished("Finished"),
        LongAnswer("A long answer"),
        Pictures("Pictures"),
        LongDay("A long day"),
        LongDayGoesOn("A long day that goes on"),
        Stopped("Stopped"),
        NothingAsked("Nothing asked yet"),
        Loading("Reading the conversation"),
        Unavailable("No conversation to read"),
        WorkingThenAsks("Working, then asks"),
        SubAgents("Subagents at work"),
        SubAgentAsks("A subagent asks"),
    }

    init {
        play = this.scope.launch {
            delay(READ_MS)
            show(first)
        }
    }

    fun show(scene: Scene) {
        play?.cancel()
        val sample = SampleConversation
        when (scene) {
            Scene.Working -> set(AgentStatus.Working("Editing timeout.test.ts"), sample.working)
            Scene.AsksPermission -> set(AgentStatus.Waiting, sample.tested, sample.permission(now()))
            Scene.AsksRisky -> set(AgentStatus.Waiting, sample.tested, sample.risky(now()))
            Scene.DialogOpen -> set(AgentStatus.Waiting, sample.edits)
            Scene.AsksToChoose -> set(AgentStatus.Waiting, sample.edits, sample.choice(now()))
            Scene.Finished -> set(AgentStatus.Finished, sample.finished)
            Scene.LongAnswer -> set(AgentStatus.Finished, SampleAnswers.long())
            Scene.Pictures -> set(AgentStatus.Finished, SampleAnswers.pictures())
            Scene.LongDay -> set(AgentStatus.Finished, SampleLong.day())
            Scene.LongDayGoesOn -> {
                val day = SampleLong.day()
                set(AgentStatus.Working("Editing timeout.test.ts"), day)
                thenPlay {
                    repeat(GROWS) {
                        delay(GROW_MS)
                        _items.value = day + SampleLong.growing(words = 4 * it + 4)
                    }
                    doing.value = AgentStatus.Finished
                }
            }
            Scene.Stopped -> set(AgentStatus.Stopped(sample.STOPPED), sample.edits)
            Scene.NothingAsked -> set(AgentStatus.Ready, emptyList())
            Scene.Loading -> set(AgentStatus.Loading, emptyList())
            Scene.Unavailable -> set(AgentStatus.Unavailable, emptyList())
            Scene.SubAgents -> set(AgentStatus.Working("Waiting for 1 agent"), SampleSubAgents.items(now()))
            Scene.SubAgentAsks -> set(AgentStatus.Waiting, SampleSubAgents.items(now()), SampleSubAgents.ask(now()))
            Scene.WorkingThenAsks -> {
                set(AgentStatus.Working("Editing timeout.test.ts"), sample.working)
                thenPlay {
                    delay(STEP_MS)
                    add(Step(id(), Step.Kind.Edit, "Edited timeout.test.ts", added = 3, removed = 3))
                    doing.value = AgentStatus.Working("Running pnpm test auth")
                    delay(STEP_MS)
                    add(Step(id(), Step.Kind.Run, "Ran pnpm test auth", result = "25 passed"))
                    add(sample.tested.last())
                    delay(STEP_MS)
                    _ask.value = sample.permission(now())
                    doing.value = AgentStatus.Waiting
                }
            }
        }
    }

    override suspend fun commands(): List<AgentCommand>? = commands

    override fun reply(text: String, failed: ((Unsent) -> Unit)?, done: () -> Unit) {
        if (!online) return
        add(Prompt(id(), text))
        done()
        goOn(text, "Thinking") { add(Message(id(), "Understood. I’ll do that first and tell you when it is done.")) }
    }

    /** What the phone sent, as an agent has it in its prompt. False while something is asked. */
    fun hand(text: String, pictures: List<PictureRef>, files: List<SentFile> = emptyList()): Boolean {
        if (_ask.value != null) return false
        val labels = pictures.indices.joinToString(" ") { "[Image #${it + 1}]" }
        add(Prompt(id(), "$labels $text".trim(), pictures, files))
        if (pictures.isEmpty()) goOn(text, "Reading the file") { add(Message(id(), "I have read it. I’ll go by what it says.")) }
        else goOn(text, "Looking at the picture") { add(Message(id(), "I see it. I’ll look at what draws this part.")) }
        return true
    }

    /** What the Mac says to the next approval, in place of taking it. */
    var refuses: String? = null

    /** Whether it is not known if the refused answer arrived. */
    var unsure = false

    override fun approve(ask: String, refused: (String, Boolean) -> Unit) {
        val asked = _ask.value as? AgentAsk.Permission ?: return
        refuses?.let {
            refuses = null
            return refused(it, unsure)
        }
        if (!online || asked.id != ask) return
        goOn("Yes", "Running ${asked.command}") {
            add(Step(id(), Step.Kind.Run, "Ran ${asked.command}", result = "done"))
            add(Message(id(), "That went through. The fix can be checked on staging now."))
        }
    }

    override fun deny(ask: String, refused: (String, Boolean) -> Unit) {
        if (!online || _ask.value?.id != ask) return
        goOn("No", "Thinking") { add(Message(id(), "All right, I won’t run it. The fix stays on this branch.")) }
    }

    override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) {
        val asked = _ask.value as? AgentAsk.Choice ?: return
        if (!online || asked.id != ask) return
        val option = asked.options.getOrNull(index) ?: return
        goOn(option.label, "Editing session.ts") {
            add(Step(id(), Step.Kind.Edit, "Edited session.ts", added = 9, removed = 2))
            add(Message(id(), "Expired sessions now follow **${option.label.lowercase()}**."))
        }
    }

    override fun detail(id: String) {
        scope.launch {
            delay(DETAIL_MS)
            _items.update { old ->
                old.map { if (it is Step && it.id == id) it.copy(detail = SampleConversation.detail(it)) else it }
            }
        }
    }

    override fun restart() {
        if (!online || doing.value !is AgentStatus.Stopped) return
        doing.value = AgentStatus.Loading
        thenPlay {
            delay(STEP_MS)
            doing.value = AgentStatus.Finished
        }
    }

    override fun close() {
        if (--readers > 0) return
        onClosed()
        scope.cancel()
    }

    private fun goOn(answer: String, activity: String, end: () -> Unit) {
        onAnswer(answer)
        _ask.value = null
        doing.value = AgentStatus.Working(activity)
        thenPlay {
            delay(STEP_MS)
            end()
            doing.value = AgentStatus.Finished
        }
    }

    private fun thenPlay(block: suspend () -> Unit) {
        play?.cancel()
        play = scope.launch { block() }
    }

    private fun set(status: AgentStatus, items: List<AgentItem>, ask: AgentAsk? = null) {
        _items.value = items
        _ask.value = ask
        _info.value = SampleConversation.info.takeIf { status !is AgentStatus.Loading && status != AgentStatus.Unavailable }
        _agentsRunning.value = items.count { (it as? Step)?.agent?.state == SubAgent.State.Running }
        doing.value = status
    }

    private fun add(item: AgentItem) = _items.update { it + item }

    private fun id() = "new ${nextId++}"

    companion object {
        const val READ_MS = 600L
        const val DETAIL_MS = 300L
        const val STEP_MS = 2_500L
        const val GROW_MS = 250L
        const val GROWS = 240
    }
}

/** Without the link, all that is known of the agent is what it was doing before. */
private fun seenThrough(doing: AgentStatus, link: LinkState): AgentStatus =
    if (link is LinkState.Connected) doing else AgentStatus.ReadOnly(doing)
