package dev.yoloforge.mobile

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONObject

/** Existing on-device format and key alias, also used by pre-Kotlin installations. */
internal class Vault(context: Context) : RecordStore {
    private val context = context.applicationContext

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (!store.containsAlias(ALIAS)) {
            val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            generator.init(
                KeyGenParameterSpec.Builder(
                    ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build(),
            )
            generator.generateKey()
        }
        return store.getKey(ALIAS, null) as SecretKey
    }

    @Throws(Exception::class)
    override fun get(name: String): JSONObject? = synchronized(Vault::class.java) {
        val saved = context.getSharedPreferences("vault", Context.MODE_PRIVATE)
            .getString(name, null) ?: return null
        val envelope = JSONObject(saved)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE, key(),
            GCMParameterSpec(128, Base64.decode(envelope.getString("iv"), Base64.NO_WRAP)),
        )
        cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
        JSONObject(
            String(cipher.doFinal(Base64.decode(envelope.getString("data"), Base64.NO_WRAP)), Charsets.UTF_8),
        )
    }

    @Throws(Exception::class)
    override fun put(name: String, value: JSONObject?) {
        synchronized(Vault::class.java) {
            val edit = context.getSharedPreferences("vault", Context.MODE_PRIVATE).edit()
            if (value == null) {
                if (!edit.remove(name).commit()) throw Exception("Lokales Speichern fehlgeschlagen")
                return
            }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key())
            cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
            val envelope = JSONObject()
                .put("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .put(
                    "data",
                    Base64.encodeToString(cipher.doFinal(value.toString().toByteArray(Charsets.UTF_8)), Base64.NO_WRAP),
                )
            if (!edit.putString(name, envelope.toString()).commit()) {
                throw Exception("Lokales Speichern fehlgeschlagen")
            }
        }
    }

    private companion object {
        const val ALIAS = "yoloforge.device"
    }
}
