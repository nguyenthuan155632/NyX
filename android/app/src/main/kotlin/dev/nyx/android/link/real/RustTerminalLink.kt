package dev.nyx.android.link.real

import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.pane
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

/** The terminals of a real Mac. */
internal class RustTerminalLink(private val wire: Wire) : TerminalLink {
    private val panes = ConcurrentHashMap<Long, Terminal>()

    init {
        wire.add(object : Wire.Taker {
            override fun take(event: Event) {
                when (event) {
                    is Event.Term -> panes[event.pane]?.show(event.screen)
                    is Event.TermEnded -> panes[event.pane]?.end(event.status)
                    else -> Unit
                }
            }

            override fun up() = panes.values.forEach { it.up() }
            override fun down() = panes.values.forEach { it.down() }
            override fun forget() = panes.values.forEach { it.forget() }
        })
    }

    override fun open(pane: Long): TerminalSession {
        val terminal = panes.computeIfAbsent(pane) { Terminal(wire, pane) }
        terminal.enter()
        return View(terminal)
    }

    /** One of those who look at a terminal. */
    private class View(private val terminal: Terminal) : TerminalSession by terminal {
        private val left = AtomicBoolean()

        override fun close() {
            if (!left.getAndSet(true)) terminal.leave()
        }
    }

    private class Terminal(wire: Wire, private val pane: Long) : Followed(wire), TerminalSession {
        private val _status = MutableStateFlow<TermStatus>(TermStatus.Opening)
        override val status: StateFlow<TermStatus> = _status.asStateFlow()

        private val _screen = MutableStateFlow<TermScreen?>(null)
        override val screen: StateFlow<TermScreen?> = _screen.asStateFlow()

        /** The windows on the Mac decide it. */
        override val canResize get() = false

        override val opening get() = Request.TermOpen(pane)
        override val closing get() = Request.TermClose(pane)

        override fun asked() {
            if (_screen.value == null) _status.value = TermStatus.Opening
        }

        override fun opened(result: JsonElement) = put(CoreJson.read<TermScreen>(result))

        override fun refused(why: String) {
            val gone = why == NO_PANE || wire.workspace.value?.let { it.pane(pane) == null } == true
            _status.value = if (gone) TermStatus.Closed else TermStatus.Failed(why.sentence())
        }

        override fun lost() {
            if (_status.value != TermStatus.Closed) _status.value = TermStatus.ReadOnly(wire.lostAt)
        }

        fun forget() {
            _screen.value = null
            _status.value = TermStatus.Opening
        }

        fun show(screen: TermScreen) {
            if (hears()) put(screen)
        }

        fun end(status: TermStatus) {
            if (!hears()) return
            ended()
            _status.value = status
        }

        private fun put(screen: TermScreen) {
            _screen.value = screen
            _status.value = TermStatus.Live
        }

        override suspend fun history(before: Long, count: Int): List<TermLine> {
            val pages = ArrayDeque<List<TermLine>>()
            var above = before
            var left = count
            while (left > 0) {
                val most = minOf(left, MOST_LINES)
                val page = wire.read<History>("read the history", Request.TermHistory(pane, above, most)).getOrNull()
                // Lines that end somewhere else have no place here.
                if (page == null || page.first + page.lines.size != above) break
                pages.addFirst(page.lines)
                above = page.first
                left -= page.lines.size
                if (page.lines.size < most) break
            }
            return pages.flatten()
        }

        override fun type(text: String) = typed(text)

        override fun key(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) =
            act("press ${key.name}", Request.TermKeyPress(pane, key, ctrl, alt, shift), input = true, again = again)

        override fun paste(text: String) = when {
            text.encodeToByteArray().size > MOST_PASTED -> wire.tell("That text is too long to paste from here.")
            else -> act("paste", Request.TermPaste(pane, text), input = true)
        }

        override fun typing(text: String) = Request.TermType(pane, text)

        override fun resize(cols: Int, rows: Int) = Unit

        override fun split(right: Boolean) = act("split the pane", Request.PaneSplit(pane, right))

        override suspend fun closePane(force: Boolean): CloseAnswer =
            wire.read<CloseAnswer>("close the pane", Request.PaneClose(pane, force)).getOrElse {
                wire.tell(it.message.orEmpty())
                CloseAnswer.Unreachable
            }

        override fun close() = leave()
    }

    @Serializable
    private class History(val first: Long, val lines: List<TermLine>)

    private companion object {
        /** As the Mac says it. */
        const val NO_PANE = "there is no such pane"

        /** In one reply. */
        const val MOST_LINES = 500
        const val MOST_PASTED = 256 * 1024
    }
}

/** What the Mac says begins small and has no full stop. */
internal fun String.sentence(): String =
    trim().trimEnd('.').replaceFirstChar { it.uppercase() }.ifEmpty { "Something went wrong on the Mac" } + "."
