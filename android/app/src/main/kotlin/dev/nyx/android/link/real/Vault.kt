package dev.nyx.android.link.real

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Encrypts short texts with AES-GCM. The [context] of a text has to be the same again to decrypt it. */
internal class Vault(private val key: () -> SecretKey = ::keystoreKey) {
    fun seal(text: String, context: String): String {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(context.toByteArray())
        val sealed = cipher.doFinal(text.toByteArray())
        return "${encode(cipher.iv)}:${encode(sealed)}"
    }

    /** Throws when [sealed] was changed, or was made with another key or context. */
    fun open(sealed: String, context: String): String {
        val (iv, text) = sealed.split(':').also { require(it.size == 2) }.map(Base64.getDecoder()::decode)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, iv))
        cipher.updateAAD(context.toByteArray())
        return String(cipher.doFinal(text))
    }

    private fun encode(bytes: ByteArray) = Base64.getEncoder().encodeToString(bytes)

    private companion object {
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val TAG_BITS = 128
    }
}

private const val KEYSTORE = "AndroidKeyStore"
private const val ALIAS = "nyx-pairing"

/** The key of this app in the Android Keystore, which never leaves it. Made on first use. */
private fun keystoreKey(): SecretKey = try {
    keyOfApp()
} catch (e: ProviderException) {
    // What the Keystore throws when it is out of order, which is not checked otherwise.
    throw GeneralSecurityException(e)
}

private fun keyOfApp(): SecretKey {
    val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
    val spec = KeyGenParameterSpec.Builder(ALIAS, purposes)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
}
