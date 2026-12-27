package dev.nyx.android.link.real

import android.app.Application
import android.net.ConnectivityManager
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.SocketException

/** What the phone itself is connected to. */
internal interface PhoneNetwork {
    fun online(): Boolean

    /** Whether the phone has an address in a tailnet. */
    fun tailscale(): Boolean
}

internal class SystemNetwork(app: Application) : PhoneNetwork {
    private val connectivity = app.getSystemService(ConnectivityManager::class.java)

    override fun online() = connectivity.activeNetwork != null

    override fun tailscale() = try {
        NetworkInterface.getNetworkInterfaces()?.asSequence().orEmpty()
            .flatMap { it.inetAddresses.asSequence() }
            .any { it is Inet4Address && isTailscaleV4(it.hostAddress.orEmpty()) }
    } catch (_: SocketException) {
        // Not to be told: then it is not blamed either.
        true
    }
}
