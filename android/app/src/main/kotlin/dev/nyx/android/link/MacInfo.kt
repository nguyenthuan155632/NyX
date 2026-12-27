package dev.nyx.android.link

/** What is known about the paired Mac besides its name. Times are in Unix seconds. */
data class MacInfo(
    val name: String,
    /** Its name on the network and its address, such as "macbook-pro" and "100.64.0.12". */
    val host: String?,
    val address: String?,
    val route: Route,
    val pairedAt: Long?,
    /** When the link was last up. Null while it is up. */
    val lastSeen: Long?,
) {
    enum class Route { Tailscale, LocalNetwork }
}
