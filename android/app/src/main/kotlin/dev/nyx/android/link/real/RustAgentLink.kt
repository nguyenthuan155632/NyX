package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentCommand
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentLink
import dev.nyx.android.link.AgentSession
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.StepDetail
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.pane
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

/** The conversations of the agents of a real Mac. */
internal class RustAgentLink(private val wire: Wire) : AgentLink {
    /** By the pane and, of a subagent, the step that started it. */
    private val talks = ConcurrentHashMap<Pair<Long, String?>, Talk>()

    init {
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                when (event) {
                    is Event.Agent -> talks[event.pane to null]?.show(event.view, event.reset)
                    is Event.SubAgent -> talks[event.pane to event.item]?.show(event.view, event.reset)
                    // An agent may have begun where none was.
                    is Event.Changed -> talks.values.forEach { it.look() }
                    else -> Unit
                }
            }

            override fun up() = talks.values.forEach { it.up() }
            override fun down() = talks.values.forEach { it.down() }
            override fun forget() = talks.values.forEach { it.forget() }
        })
    }

    override fun open(pane: Long): AgentSession = view(pane, null)

    override fun openSub(pane: Long, item: String): AgentSession = view(pane, item)

    private fun view(pane: Long, sub: String?): AgentSession {
        val talk = talks.computeIfAbsent(pane to sub) { Talk(wire, pane, sub) }
        talk.enter()
        return View(talk)
    }

    /** Without reading the conversation. A Mac that has none to give takes a line of text. */
    override fun answers(pane: Long): AskAnswers = object : AskAnswers {
        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = send(Request.AgentApprove(pane, ask), "Yes", refused)

        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = send(Request.AgentDeny(pane, ask), "No", refused)

        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) {
            val asked = wire.workspace.value.pane(pane)?.ask as? AgentAsk.Choice
            send(Request.AgentChoose(pane, ask, index), asked?.takeIf { it.id == ask }?.options?.getOrNull(index)?.label, refused)
        }

        private fun send(request: Request, text: String?, refused: (String, Boolean) -> Unit) {
            wire.scope.launch {
                val structured = wire.session.value?.features.orEmpty().contains(AGENT)
                val plain = text?.let { Request.Answer(pane, it) }
                wire.act(wire.words.text(R.string.do_send_the_answer), if (structured || plain == null) request else plain)
                    .onFailure {
                        val unsure = (it as? NotDone)?.unsure == true
                        wire.tell(if (unsure) wire.words.answerMayBeThere(it.message.orEmpty()) else it.message.orEmpty())
                        refused(it.message.orEmpty(), unsure)
                    }
            }
        }
    }

    override suspend fun picture(pane: Long, item: String, picture: String, maxSide: Int, sub: String?): Loaded<PictureData> =
        when (val answer = wire.picture(Request.AgentPicture(pane, item, picture, maxSide, sub))) {
            is Loaded.Failed -> answer.copy(gone = NO_PICTURE in answer.message)
            else -> answer
        }

    override suspend fun startLike(pane: Long): Long? = wire.scope.async {
        wire.read<Started>(wire.words.text(R.string.do_start_a_new_session), Request.AgentLike(pane))
            .onFailure { wire.tell(wire.words.told(it)) }
            .getOrNull()?.pane
    }.await()

    /** One of those who read a conversation. */
    private class View(private val talk: Talk) : AgentSession by talk {
        private val left = AtomicBoolean()

        override fun close() {
            if (!left.getAndSet(true)) talk.leave()
        }
    }

    /** With [sub] it is that of a subagent, which is only read. */
    private class Talk(wire: Wire, private val pane: Long, private val sub: String?) : Followed(wire), AgentSession {
        private val _status = MutableStateFlow<AgentStatus>(AgentStatus.Loading)
        override val status: StateFlow<AgentStatus> = _status.asStateFlow()

        private val _items = MutableStateFlow<List<AgentItem>>(emptyList())
        override val items: StateFlow<List<AgentItem>> = _items.asStateFlow()

        private val _ask = MutableStateFlow<AgentAsk?>(null)
        override val ask: StateFlow<AgentAsk?> = _ask.asStateFlow()

        private val _info = MutableStateFlow<AgentInfo?>(null)
        override val info: StateFlow<AgentInfo?> = _info.asStateFlow()

        private val _agentsRunning = MutableStateFlow(0)
        override val agentsRunning: StateFlow<Int> = _agentsRunning.asStateFlow()

        private val _refusal = MutableStateFlow<String?>(null)
        override val refusal: StateFlow<String?> = _refusal.asStateFlow()

        private val _unsent = MutableStateFlow<Unsent?>(null)
        override val unsent: StateFlow<Unsent?> = _unsent.asStateFlow()

        /** As the Mac said it last. */
        private var view = Conversation(AgentStatus.Loading)

        /** Read by scrolling back, or no longer among what the Mac sends. The oldest first. */
        private var older = emptyList<AgentItem>()
        private var allRead = false
        private val _readingOlder = MutableStateFlow(false)
        override val readingOlder: StateFlow<Boolean> = _readingOlder.asStateFlow()
        private val details = mutableMapOf<String, StepDetail>()

        /** The ask that was answered here, until the Mac says what came of it. */
        private var answered: String? = null
        private var none = false

        override val opening get() = if (sub == null) Request.AgentOpen(pane) else Request.AgentSub(pane, sub)
        override val closing get() = if (sub == null) Request.AgentClose(pane) else Request.AgentSubClose(pane, sub)

        override fun opened(result: JsonElement) = put(CoreJson.read<Conversation>(result), reset = true)

        override fun refused(why: String) {
            none = true
            _refusal.value = why.takeIf { it.isNotBlank() }
            put(Conversation(AgentStatus.Unavailable), reset = true)
        }

        override fun lost() = draw()

        fun forget() {
            view = Conversation(AgentStatus.Loading)
            older = emptyList()
            details.clear()
            answered = null
            _unsent.value = null
            draw()
        }

        fun show(new: Conversation, reset: Boolean) {
            if (hears()) put(new, reset)
        }

        fun look() {
            if (none && !isOpen) up()
        }

        private fun put(new: Conversation, reset: Boolean) {
            if (reset) {
                // The details stay for steps that are the same: a new session begins with all of it once more.
                val same = new.items.toSet()
                val known = view.items.filter { it in same }.map { it.id }.toSet()
                details.keys.retainAll(known)
                older = before(new)
                if (older.isEmpty()) allRead = false
            } else {
                val first = new.items.firstOrNull()?.id
                val gone = view.items.takeWhile { it.id != first }
                if (first != null && gone.size < view.items.size) {
                    // One that was told again went by twice, and is there as it was told last.
                    val told = gone.mapTo(HashSet()) { it.id }
                    older = older.filter { it.id !in told } + gone
                }
                val before = view.items.associateBy { it.id }
                new.items.filter { it.id in details && before[it.id] != it }.forEach { detail(it.id) }
            }
            none = new.status == AgentStatus.Unavailable && none
            if (!none) _refusal.value = null
            // One can begin as another ends: the count is the same then.
            val worked = view.items.filter { it.works }.mapTo(HashSet()) { it.id }
            val begun = new.items.count { it.works && it.id !in worked }
            val fewer = new.agentsRunning < view.agentsRunning + begun
            view = new
            if (new.ask?.id != answered) answered = null
            draw()
            if (fewer && !reset || reset && older.any { it.works }) lookAtOlderAgents()
        }

        /**
         * What is known from before the first item of [new], when that is the same conversation: after a lost connection the
         * Mac says anew what is newest, and whoever reads further up stays there. Empty when it is another one.
         */
        private fun before(new: Conversation): List<AgentItem> {
            val known = (older + view.items).distinctBy { it.id }
            val at = known.indexOfFirst { it.id == new.items.firstOrNull()?.id }
            if (at <= 0) return emptyList()
            // Some ids come again in another conversation, but not with the same words.
            val same = known[at] == new.items.first() || known.getOrNull(at + 1)?.id?.let { it == new.items.getOrNull(1)?.id } == true
            return if (same) known.take(at) else emptyList()
        }

        /**
         * One of the subagents is done. Of a step that is no longer among the newest the Mac says only that, by the count, so
         * those that are thought to work are read again: else they would work here forever.
         */
        private fun lookAtOlderAgents() {
            // Hundreds may end one after the other: they are read by the page, and never twice at once.
            if (looking?.isActive == true) {
                lookAgain = true
                return
            }
            looking = wire.scope.launch {
                do {
                    lookAgain = false
                    readOlderAgents()
                    delay(LOOKS_EVERY_MS)
                } while (lookAgain)
            }
        }

        private suspend fun readOlderAgents() {
            // Where those begin that were read already.
            var from = Int.MAX_VALUE
            while (true) {
                val left = older.take(from)
                val (first, last) = left.indexOfFirst { it.works } to left.indexOfLast { it.works }
                val after = (older + view.items.take(1)).getOrNull(last + 1)
                if (last < 0 || after == null) return
                val count = minOf(last - first + 1, OLDER)
                val page = wire.read<Page>(wire.words.text(R.string.do_read_on), Request.AgentOlder(pane, after.id, count, sub)).getOrNull()?.items ?: return
                val now = page.associateBy { it.id }
                val news = older.map { if (it.works) now[it.id] ?: it else it }
                if (news != older) {
                    older = news
                    draw()
                }
                // The Mac gives fewer when they are long. Those that it does not know are left as they are.
                from = older.indexOfFirst { it.id in now }.takeIf { it in 0..last } ?: last
            }
        }

        private var looking: Job? = null
        private var lookAgain = false
        private val AgentItem.works get() = (this as? AgentItem.Step)?.agent?.state == SubAgent.State.Running

        private fun draw() {
            // What the Mac tells again is only there once, as the newest says it.
            val newest = view.items.distinctBy { it.id }
            val told = newest.mapTo(HashSet()) { it.id }
            _items.value = (older.filter { it.id !in told } + newest).filter { it !is AgentItem.Unknown }.map { item ->
                val detail = details[item.id]
                if (item is AgentItem.Step && detail != null) item.copy(detail = detail) else item
            }
            val pending = view.ask != null && view.ask?.id == answered
            _ask.value = view.ask.takeUnless { pending }
            _info.value = view.info
            _agentsRunning.value = view.agentsRunning
            _status.value = when {
                wire.session.value == null -> AgentStatus.ReadOnly(view.status)
                pending && view.status == AgentStatus.Waiting -> AgentStatus.Working()
                else -> view.status
            }
        }

        override fun reply(text: String, failed: ((Unsent) -> Unit)?, done: () -> Unit) {
            val run = wire.session.value?.run
            act(wire.words.text(R.string.do_send_the_reply), Request.AgentReply(pane, text), done = done) { failure ->
                val unsure = failure.why.takeIf { failure.unsure }
                if (failed != null) return@act failed(Unsent(text, unsure, run))
                // Another one may have failed just before, and not be taken yet.
                _unsent.update { if (it == null) Unsent(text, unsure, run) else Unsent("${it.text}\n$text", it.unsure ?: unsure, it.run ?: run) }
            }
        }

        /** A Mac that refuses, or does not know the request, has none to offer. */
        override suspend fun commands(): List<AgentCommand>? =
            when (val answer = wire.ask(Request.AgentCommands(pane))) {
                is Answer.Ok -> try {
                    CoreJson.read<Commands>(answer.value).commands
                } catch (e: IllegalArgumentException) {
                    emptyList()
                }
                is Answer.Failed -> if (answer.error.leavesOpen) null else emptyList()
            }

        override fun takeUnsent() {
            _unsent.value = null
        }

        override fun approve(ask: String, refused: (String, Boolean) -> Unit) = answer(ask, Request.AgentApprove(pane, ask), refused)

        override fun deny(ask: String, refused: (String, Boolean) -> Unit) = answer(ask, Request.AgentDeny(pane, ask), refused)

        override fun choose(ask: String, index: Int, refused: (String, Boolean) -> Unit) =
            answer(ask, Request.AgentChoose(pane, ask, index), refused)

        /** An answer the Mac does not take was given to something that is no longer asked, so it is asked for anew. */
        private fun answer(ask: String, request: Request, refused: (String, Boolean) -> Unit) {
            wire.scope.launch {
                answered = ask
                draw()
            }
            act(wire.words.text(R.string.do_send_the_answer), request) { failure ->
                answered = null
                draw()
                again()
                refused(failure.why, failure.unsure)
            }
        }

        override fun detail(id: String) {
            wire.scope.launch {
                if (details[id] is StepDetail.Unread) {
                    details -= id
                    draw()
                }
                wire.read<StepDetail>(wire.words.text(R.string.do_read_this_step), Request.AgentDetail(pane, id, sub))
                    .onSuccess { details[id] = it }
                    // It is said where it would have been.
                    .onFailure { if (id !in details) details[id] = StepDetail.Unread(it.message.orEmpty()) }
                draw()
            }
        }

        override fun older() {
            wire.scope.launch {
                val first = (older + view.items).firstOrNull()?.id ?: return@launch
                if (allRead || _readingOlder.value || !isOpen) return@launch
                _readingOlder.value = true
                val page = try {
                    wire.read<Page>(wire.words.text(R.string.do_read_on), Request.AgentOlder(pane, first, OLDER, sub)).getOrNull()
                } finally {
                    _readingOlder.value = false
                }
                // Another conversation may have begun meanwhile.
                if (page == null || (older + view.items).firstOrNull()?.id != first) return@launch
                val known = (older + view.items).map { it.id }.toSet()
                older = page.items.filter { it.id !in known } + older
                allRead = !page.more || page.items.isEmpty()
                draw()
            }
        }

        override fun restart() = act(wire.words.text(R.string.do_start_the_agent_again), Request.AgentRestart(pane))

        override fun close() = leave()
    }

    @Serializable
    private class Started(val pane: Long)

    @Serializable
    private class Commands(val commands: List<AgentCommand>)

    @Serializable
    private class Page(val items: List<AgentItem>, val more: Boolean = false)

    private companion object {
        const val AGENT = "agent"
        const val OLDER = 50

        /** What the Mac says of a picture that it does not have any more. */
        const val NO_PICTURE = "picture is not there any more"

        /** Between two looks at subagents that are far above. */
        const val LOOKS_EVERY_MS = 300L
    }
}
