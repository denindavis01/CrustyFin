package io.github.denindavis01.crustyfin

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import io.github.denindavis01.crustyfin.core.TokenKeys
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val STORE = "AndroidKeyStore"
private const val ALIAS = "crustyfin-tokens"
private const val PREFIX = "aks:v1:"
private const val IV_BYTES = 12
private const val TAG_BITS = 128

/**
 * Encrypts sign-in tokens with a key that stays in Android's keystore. When that fails the answer is
 * empty, which the core treats as signed out: a token is never saved readable.
 */
class DeviceKeys : TokenKeys {
    override fun protect(plaintext: String): String = orEmpty("save") {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        PREFIX + Base64.encodeToString(cipher.iv + cipher.doFinal(plaintext.toByteArray()), Base64.NO_WRAP)
    }

    override fun unprotect(stored: String): String = orEmpty("read") {
        if (!stored.startsWith(PREFIX)) return@orEmpty ""
        val sealed = Base64.decode(stored.removePrefix(PREFIX), Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
        String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES))
    }

    @Synchronized
    private fun key(): SecretKey {
        val store = KeyStore.getInstance(STORE).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec
            .Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
            init(spec)
            generateKey()
        }
    }

    // Keystores fail in many ways on real devices, some with unchecked exceptions.
    private inline fun orEmpty(what: String, work: () -> String): String = try {
        work()
    } catch (e: Exception) {
        Log.e("crustyfin", "Couldn't $what a sign-in", e)
        ""
    }
}
