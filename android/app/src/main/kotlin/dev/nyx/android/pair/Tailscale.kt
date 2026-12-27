package dev.nyx.android.pair

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import androidx.core.net.toUri

private const val TAILSCALE = "com.tailscale.ipn"

/** Opens the Tailscale app, or its page in the store when it is not installed. */
fun Context.openTailscale() {
    val app = packageManager.getLaunchIntentForPackage(TAILSCALE)
    val store = Intent(Intent.ACTION_VIEW, "market://details?id=$TAILSCALE".toUri())
    val web = Intent(Intent.ACTION_VIEW, "https://play.google.com/store/apps/details?id=$TAILSCALE".toUri())
    for (intent in listOfNotNull(app, store, web)) {
        try {
            startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        } catch (_: ActivityNotFoundException) {
            // A phone without a store: try the next one.
        }
    }
}
