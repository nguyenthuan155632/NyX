package dev.nyx.android.link.real

import android.content.Context
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import javax.crypto.KeyGenerator

/** With a key of the JVM: the Keystore is only on a phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class StoredPairingTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val key = newKey()
    private val store = StoredPairing(context, Vault { key })
    private val pairing = Pairing(Credentials("ab", "secret"), "Studio", listOf("studio:47600", "10.0.0.2:47600"))

    private fun newKey() = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()

    @Test
    fun `a pairing is kept, and its key is not readable`() {
        assertNull(store.mac())
        assertNull(store.load())
        store.save(pairing)
        assertEquals("Studio", store.mac())
        assertEquals(pairing, StoredPairing(context, Vault { key }).load())
        val file = context.getSharedPreferences("pairing", Context.MODE_PRIVATE).all.toString()
        assertFalse(file, file.contains("secret"))
    }

    @Test
    fun `forgetting leaves only the addresses`() {
        store.save(pairing)
        store.forget()
        assertNull(store.mac())
        assertNull(store.load())
        assertEquals(pairing.addresses, store.lastAddresses())
        assertEquals(1, context.getSharedPreferences("pairing", Context.MODE_PRIVATE).all.size)
    }

    @Test
    fun `a pairing from another phone is not readable`() {
        store.save(pairing)
        assertNull(StoredPairing(context, newKey().let { Vault { it } }).load())
    }

    @Test
    fun `a text is bound to its context and never looks the same twice`() {
        val vault = Vault { key }
        assertEquals("text", vault.open(vault.seal("text", "a"), "a"))
        assertNotEquals(vault.seal("text", "a"), vault.seal("text", "a"))
        assertNull(runCatching { vault.open(vault.seal("text", "a"), "b") }.getOrNull())
    }
}
