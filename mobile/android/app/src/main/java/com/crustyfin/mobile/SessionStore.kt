package com.crustyfin.mobile

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.spec.GCMParameterSpec

class SessionStore(context: Context) {
    private val prefs = context.getSharedPreferences("crustyfin_session", Context.MODE_PRIVATE)

    fun save(session: Session) {
        val encryptedToken = encrypt(session.token) ?: return
        prefs.edit()
            .putString("serverUrl", session.serverUrl)
            .putString("userId", session.userId)
            .putString("username", session.username)
            .putString("serverName", session.serverName)
            .putString("serverId", session.serverId)
            .putString("primaryImageTag", session.primaryImageTag)
            .putString("token", encryptedToken)
            .apply()
    }

    fun load(): Session? {
        val serverUrl = prefs.getString("serverUrl", null) ?: return null
        val userId = prefs.getString("userId", null) ?: return null
        val username = prefs.getString("username", null) ?: return null
        val encrypted = prefs.getString("token", null) ?: return null
        val token = decrypt(encrypted) ?: return null
        return Session(
            serverUrl = serverUrl,
            userId = userId,
            username = username,
            token = token,
            serverName = prefs.getString("serverName", null),
            serverId = prefs.getString("serverId", null),
            primaryImageTag = prefs.getString("primaryImageTag", null),
        )
    }

    fun clear() {
        prefs.edit().clear().apply()
    }

    private fun key(): java.security.Key {
        val store = KeyStore.getInstance("AndroidKeyStore")
        store.load(null)
        if (!store.containsAlias(KEY_ALIAS)) {
            val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            val spec = KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
                .build()
            generator.init(spec)
            generator.generateKey()
        }
        return requireNotNull(store.getKey(KEY_ALIAS, null))
    }

    private fun encrypt(value: String): String? = runCatching {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val encrypted = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
        Base64.encodeToString(cipher.iv + encrypted, Base64.NO_WRAP)
    }.getOrNull()

    private fun decrypt(value: String): String? = runCatching {
        val bytes = Base64.decode(value, Base64.NO_WRAP)
        if (bytes.size <= GCM_IV_BYTES) error("Invalid encrypted session")
        val iv = bytes.copyOfRange(0, GCM_IV_BYTES)
        val encrypted = bytes.copyOfRange(GCM_IV_BYTES, bytes.size)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(GCM_TAG_BITS, iv))
        String(cipher.doFinal(encrypted), Charsets.UTF_8)
    }.getOrNull()

    private companion object {
        const val KEY_ALIAS = "crustyfin_session_token"
        const val GCM_IV_BYTES = 12
        const val GCM_TAG_BITS = 128
    }
}
