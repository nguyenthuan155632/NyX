package dev.nyx.android.attach

import android.net.Uri
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.Pane
import dev.nyx.android.link.UploadLink
import dev.nyx.android.link.pane
import dev.nyx.android.words.Words
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch

/** What is on its way to each pane of the Mac, for as long as the app runs. */
class Outbox(
    private val scope: CoroutineScope,
    private val words: Words,
    private val link: NyxLink,
    private val uploads: () -> UploadLink,
    private val preparer: Preparer,
    val files: PictureFiles,
) {
    private val agents = mutableMapOf<Long, Outgoing>()
    private val terminals = mutableMapOf<Long, Pasting>()
    /** What the Mac calls its run. */
    private var run: String? = null
    private val online = link.state.map { it is LinkState.Connected }.distinctUntilChanged()

    init {
        // The panes of the next Mac have the same numbers.
        scope.launch {
            link.run.mapNotNull { it.word }.distinctUntilChanged().collect { word ->
                run = word
                agents.values.forEach { it.runs(word) }
                terminals.values.forEach { it.runs(word) }
            }
        }
        scope.launch { link.state.collect { if (it is LinkState.Unpaired || it is LinkState.JustPaired) forget() } }
    }

    fun agent(pane: Long): Outgoing = agents.getOrPut(pane) {
        val asked = link.workspace.map { it.pane(pane)?.state == Pane.State.Waiting }.distinctUntilChanged()
        Outgoing(pane, scope, words, attachments(), uploads, asked, run = link.run).also { new -> run?.let(new::runs) }
    }

    fun terminal(pane: Long): Pasting = terminals.getOrPut(pane) { Pasting(pane, scope, words, attachments(), link.run, uploads).also { new -> run?.let(new::runs) } }

    fun source(uri: Uri, after: () -> Unit = {}): Source = preparer.source(uri, after)

    /** The file behind [uri] as it is. */
    fun document(uri: Uri): Source = preparer.document(uri)

    fun source(shared: Incoming): Source = if (shared.isPicture) source(shared.uri) else document(shared.uri)

    /** What was written to a Mac that is gone is nothing for another one. */
    fun forget() {
        agents.values.forEach { it.forget() }
        terminals.values.forEach { it.cancel() }
    }

    private fun attachments() = Attachments(scope, words, uploads, online)
}
