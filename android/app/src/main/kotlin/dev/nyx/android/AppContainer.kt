package dev.nyx.android

import android.content.Context
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.settings.ThemeStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** What lives as long as the app, wired by hand. */
class AppContainer(context: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** The one line that decides how the app reaches the Mac. */
    val link: NyxLink = FakeLink(scope)

    val themes = ThemeStore(context)
}
