package dev.nyx.android.agent.commands

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.ReadingWidth
import dev.nyx.android.attach.Draft
import dev.nyx.android.design.Space
import dev.nyx.android.link.AgentCommand
import kotlinx.coroutines.delay

/** What the field for a reply offers while a "/" is typed, or a "$" to Codex. Without a [book] it offers nothing. */
@Stable
class CommandOffer(
    private val book: CommandBook?,
    private val draft: Draft,
    /** The text for which the list went away: one was taken, or it was put away. */
    kept: MutableState<String>,
) {
    private var settled by kept

    /** One was just taken. A second tap on the same button must not send it. */
    var isFresh by mutableStateOf(false)
        internal set

    /** With Return on a "/" alone the agent would run what is first in its menu. A "$" is one only where there are skills. */
    val holdsBack: Boolean
        get() = isFresh || when (draft.text.trim()) {
            "/" -> book != null
            "$" -> book?.all.orEmpty().any { it.name.startsWith('$') }
            else -> false
        }

    val shown: List<AgentCommand> by derivedStateOf {
        val typed = nameTyped(draft.text)
        if (typed == null || typed == settled) emptyList() else book?.all.orEmpty().like(typed)
    }

    /** What the button to send takes instead of sending, as the text has only a part of its name. */
    val next: AgentCommand? by derivedStateOf { book?.all.orEmpty().meantBy(draft.text) }

    /** Whether the "/" is offered as a button. */
    val hasButton: Boolean get() = book != null && !book.isEmpty && draft.text.isEmpty()

    val asks: Boolean get() = book != null && isCall(draft.text)

    fun take(command: AgentCommand) {
        draft.text = completed(command, draft.text)
        settled = draft.text
        isFresh = true
    }

    fun begin() {
        settled = ""
        draft.text = "/"
    }

    fun putAway() {
        settled = draft.text
    }

    fun opensMenu(text: String): Boolean = book?.all.orEmpty().opensMenu(text)

    suspend fun look() = book?.look()
}

@Composable
internal fun rememberCommandOffer(book: CommandBook?, draft: Draft): CommandOffer {
    // It is kept like the text it belongs to, also while the phone is turned.
    val kept = rememberSaveable { mutableStateOf("") }
    val offer = remember(book, draft) { CommandOffer(book, draft, kept) }
    LaunchedEffect(offer, offer.asks) { if (offer.asks) offer.look() }
    LaunchedEffect(offer.isFresh) {
        if (offer.isFresh) {
            delay(FRESH_MS)
            offer.isFresh = false
        }
    }
    return offer
}

@Composable
internal fun CommandsOver(offer: CommandOffer, modifier: Modifier) {
    val shown = offer.shown
    if (shown.isEmpty()) return
    BackHandler(onBack = offer::putAway)
    CommandList(
        shown,
        firstIsNext = offer.next != null && offer.next == shown.first(),
        offer::take,
        modifier.widthIn(max = ReadingWidth + 24.dp).fillMaxWidth().padding(horizontal = Space.s12),
    )
}

private const val FRESH_MS = 600L
