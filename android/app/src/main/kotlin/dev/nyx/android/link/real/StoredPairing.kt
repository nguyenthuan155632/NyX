package dev.nyx.android.link.real

import android.content.Context
import android.util.Log
import androidx.core.content.edit
import java.security.GeneralSecurityException

/**
 * [PairingStore] in the private preferences of the app. The key of the device is encrypted by the [vault] and
 * bound to the id beside it; the rest is no secret. `data_extraction_rules.xml` keeps all of it out of backups.
 */
internal class StoredPairing(context: Context, private val vault: Vault = Vault()) : PairingStore {
    private val preferences = context.getSharedPreferences("pairing", Context.MODE_PRIVATE)

    override fun mac(): String? = preferences.getString(MAC, null)

    override fun load(): Pairing? {
        val mac = mac() ?: return null
        val device = preferences.getString(DEVICE, null) ?: return null
        val sealed = preferences.getString(KEY, null) ?: return null
        val key = try {
            vault.open(sealed, device)
        } catch (e: GeneralSecurityException) {
            return unreadable(e)
        } catch (e: IllegalArgumentException) {
            return unreadable(e)
        }
        val pairedAt = preferences.getLong(PAIRED_AT, 0).takeIf { it > 0 }
        return Pairing(Credentials(device, key), mac, lastAddresses(), pairedAt)
    }

    override fun save(pairing: Pairing) {
        val (device, key) = pairing.credentials
        val sealed = vault.seal(key, device)
        preferences.edit {
            putString(MAC, pairing.mac)
            putString(DEVICE, device)
            putString(KEY, sealed)
            putString(ADDRESSES, pairing.addresses.joinToString("\n"))
            putLong(PAIRED_AT, pairing.pairedAt ?: 0)
        }
    }

    override fun forget() = preferences.edit {
        remove(MAC)
        remove(DEVICE)
        remove(KEY)
        remove(PAIRED_AT)
    }

    override fun lastAddresses(): List<String> =
        preferences.getString(ADDRESSES, null).orEmpty().lines().filter { it.isNotEmpty() }

    /** As after a restore to another phone, whose Keystore does not have the key. */
    private fun unreadable(why: Exception): Pairing? {
        Log.w("NyxLink", "The stored pairing cannot be read: ${why.javaClass.simpleName}")
        return null
    }

    private companion object {
        const val MAC = "mac"
        const val DEVICE = "device"
        const val KEY = "key"
        const val ADDRESSES = "addresses"
        const val PAIRED_AT = "paired_at"
    }
}
