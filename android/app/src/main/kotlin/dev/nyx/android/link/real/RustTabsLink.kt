package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.TabClosing
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import kotlinx.coroutines.async
import kotlinx.serialization.Serializable

/** The tabs of a real Mac. What changes them is done all the same when nobody waits for it any more. */
internal class RustTabsLink(private val wire: Wire) : TabsLink {
    override suspend fun options(): Result<SessionOptions> =
        wire.read(wire.words.text(R.string.do_read_the_options), Request.SessionOptions)

    override suspend fun start(new: TabOrder): Result<Long> = wire.scope.async {
        val request = Request.NewSession(new.window, new.folder, new.program, new.model, new.effort, new.mode, new.prompt)
        said(wire.read<Opened>(wire.words.text(R.string.do_start_a_new_session), request).map { it.pane })
    }.await()

    override suspend fun rename(tab: Long, name: String): Result<Unit> = wire.scope.async {
        said(wire.act(wire.words.text(R.string.do_rename_the_tab), Request.RenameTab(tab, name)))
    }.await()

    override suspend fun close(tab: Long, force: Boolean, listed: String?): Result<TabClosing> = wire.scope.async {
        said(wire.read<TabClosing>(wire.words.text(R.string.do_close_the_tab), Request.CloseTab(tab, force, listed)))
    }.await()

    /** When no answer came, it says that it may have been done. */
    private fun <T> said(result: Result<T>): Result<T> {
        val error = result.exceptionOrNull() as? NotDone ?: return result
        return Result.failure(NotDone(wire.words.told(error), error.unsure))
    }

    @Serializable
    private class Opened(val pane: Long)
}
