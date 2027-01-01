package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TermHistory
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermShot
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.TerminalLink
import dev.nyx.android.link.TerminalSession
import dev.nyx.android.link.pane
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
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
                    is Event.Changed -> panes.forEach { (id, terminal) -> event.workspace.pane(id)?.let { terminal.isNow(it.kind) } }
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

        /** An editor is in its place, for which the Mac may have ended it. */
        private var hidden = false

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
            _status.value = if (gone) TermStatus.Closed else TermStatus.Failed(wire.words.sentence(why))
        }

        override fun lost() {
            if (_status.value != TermStatus.Closed) _status.value = TermStatus.ReadOnly(wire.lostAt)
        }

        fun forget() {
            _screen.value = null
            _status.value = TermStatus.Opening
        }

        /** When the editor ends the terminal is there again, and the Mac does not say so by itself. */
        fun isNow(kind: Pane.Kind) {
            val was = hidden
            hidden = kind == Pane.Kind.Editor
            if (!was || hidden || isOpen) return
            if (_status.value == TermStatus.Closed) _status.value = TermStatus.Opening
            up()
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

        override suspend fun history(before: Long, count: Int): TermHistory? {
            val pages = ArrayDeque<TermHistory>()
            var above = before
            var left = count
            while (left > 0) {
                val most = minOf(left, MOST_LINES)
                val page = page(above, most) ?: break
                pages.addFirst(page)
                above = page.first
                left -= page.lines.size
                if (page.lines.size < most) break
            }
            return if (pages.isEmpty()) null else pages.joined(above)
        }

        /** Null when the Mac does not answer. */
        private suspend fun page(before: Long, count: Int): TermHistory? {
            val page = lines(before, count) ?: return null
            if (page.picturesLeftOut == null) return page
            // The pictures that were too many are told with the lines that they are in, when those are asked for alone.
            val parts = mutableListOf(page)
            while (parts.size < MOST_PARTS) {
                val last = parts.last()
                val row = last.picturesLeftOut?.row?.takeIf { it in 1 until last.lines.size } ?: break
                parts += lines(before, last.lines.size - row) ?: break
            }
            val all = parts.joined(page.first)
            return TermHistory(page.first, page.lines, all.pictures.distinct(), all.picturesLeftOut)
        }

        /** Lines that end somewhere else have no place here: then there are none. */
        private suspend fun lines(before: Long, count: Int): TermHistory? =
            wire.read<TermHistory>(wire.words.text(R.string.do_read_the_history), Request.TermHistory(pane, before, count)).getOrNull()
                ?.let { if (it.first + it.lines.size == before) it else TermHistory(before) }

        override suspend fun picture(id: String, maxSide: Int): TermShot = when (val answer = wire.picture(Request.TermPicture(pane, id, maxSide))) {
            is Loaded.Ready -> TermShot.Ready(answer.value)
            is Loaded.Failed -> TermShot.Failed(answer.message, gone = NO_PICTURE in answer.message)
            Loaded.Loading -> TermShot.Failed("")
        }

        override fun type(text: String) = typed(text)

        override fun key(key: TermKey, ctrl: Boolean, alt: Boolean, shift: Boolean, again: Boolean) =
            act(wire.words.text(R.string.do_press, key.name), Request.TermKeyPress(pane, key, ctrl, alt, shift), input = true, again = again)

        override fun paste(text: String) = when {
            text.encodeToByteArray().size > MOST_PASTED -> wire.tell(wire.words.text(R.string.link_paste_long))
            else -> act(wire.words.text(R.string.do_paste), Request.TermPaste(pane, text), input = true)
        }

        override fun typing(text: String) = Request.TermType(pane, text)

        override fun resize(cols: Int, rows: Int) = Unit

        override fun split(right: Boolean) = act(wire.words.text(R.string.do_split_the_pane), Request.PaneSplit(pane, right))

        override suspend fun closePane(force: Boolean, listed: String?): CloseAnswer =
            wire.read<CloseAnswer>(wire.words.text(R.string.do_close_the_pane), Request.PaneClose(pane, force, listed)).getOrElse {
                wire.tell(wire.words.told(it))
                CloseAnswer.Unreachable
            }

        override fun close() = leave()
    }

    private companion object {
        /** As the Mac says it. */
        const val NO_PANE = "there is no such pane"
        const val NO_PICTURE = "not in the terminal any more"

        /** In one reply. */
        const val MOST_LINES = 500

        /** How often the same lines are asked for because of their pictures. */
        const val MOST_PARTS = 12
        const val MOST_PASTED = 256 * 1024
    }
}

/**
 * These pages as one that begins with line number [first]. The rows of their pictures are counted from there. What
 * the last one leaves out is left out by all.
 */
private fun List<TermHistory>.joined(first: Long): TermHistory {
    fun TermHistory.down() = (this.first - first).toInt()
    return TermHistory(
        first,
        flatMap { it.lines },
        flatMap { page ->
            val down = page.down()
            page.pictures.map { it.copy(row = it.row + down, clip = it.clip?.let { clip -> clip.copy(row = clip.row + down) }) }
        },
        lastOrNull()?.let { page -> page.picturesLeftOut?.let { it.copy(row = it.row + page.down()) } },
    )
}
