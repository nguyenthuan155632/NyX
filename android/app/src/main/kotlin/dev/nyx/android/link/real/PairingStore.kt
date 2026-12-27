package dev.nyx.android.link.real

/** The Mac this phone is paired with. [addresses] are where it was found, the last good one first. */
internal data class Pairing(
    val credentials: Credentials,
    val mac: String,
    val addresses: List<String>,
    /** In Unix seconds. */
    val pairedAt: Long? = null,
) {
    /** The Mac answered at [addr] and calls itself [mac]. */
    fun reachedAt(addr: String, mac: String) = copy(mac = mac, addresses = (listOf(addr) + addresses).kept())

    companion object {
        private const val MOST_ADDRESSES = 6

        fun of(paired: Paired, tried: List<String>, now: Long) =
            Pairing(paired.credentials, paired.macName, (listOf(paired.addr) + tried).kept(), now)

        private fun List<String>.kept() = distinct().take(MOST_ADDRESSES)
    }
}

/** Keeps the one pairing of this phone. */
internal interface PairingStore {
    /** The name of the paired Mac, or null while there is none. Quick, for the first frame of the app. */
    fun mac(): String?

    /** The pairing, or null when there is none or it cannot be read. */
    fun load(): Pairing?

    /** Throws a [java.security.GeneralSecurityException] when the system has no key to encrypt with. */
    fun save(pairing: Pairing)

    /** Drops the pairing. The addresses stay, to find the Mac again if it is paired once more. */
    fun forget()

    fun lastAddresses(): List<String>
}
