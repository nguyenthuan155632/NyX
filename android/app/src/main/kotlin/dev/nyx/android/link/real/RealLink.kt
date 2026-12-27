package dev.nyx.android.link.real

import android.app.Application
import dev.nyx.android.link.NyxLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** The link to the NyX on the user's Mac. [phoneName] is what the Mac lists this phone as. */
fun realLink(app: Application, phoneName: String, appVersion: String): NyxLink = RustLink(
    core = NativeCore(),
    store = StoredPairing(app),
    discovery = NetworkDiscovery(app),
    wakes = wakes(app),
    phone = Phone(phoneName, appVersion),
    scope = CoroutineScope(SupervisorJob() + Dispatchers.Default.limitedParallelism(1)),
)
