package dev.yoloforge.mobile

import android.annotation.SuppressLint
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

/** Versioned on-device documents using the existing device key, with a one-time bridge import. */
internal class Vault(context: Context, private val preferencesName: String = "vault") :
    RecordStore {
    private val context = context.applicationContext

    private fun key(create: Boolean = true): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (!store.containsAlias(ALIAS)) {
            check(create) { "Existing vault device key missing; storage unchanged" }
            val generator =
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            generator.init(
                KeyGenParameterSpec.Builder(
                        ALIAS,
                        KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                    )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build()
            )
            generator.generateKey()
        }
        return store.getKey(ALIAS, null) as SecretKey
    }

    private fun decrypt(name: String, envelope: JSONObject): JSONObject {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE,
            key(create = false),
            GCMParameterSpec(128, Base64.decode(envelope.getString("iv"), Base64.NO_WRAP)),
        )
        cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
        return JSONObject(
            String(
                cipher.doFinal(Base64.decode(envelope.getString("data"), Base64.NO_WRAP)),
                Charsets.UTF_8,
            )
        )
    }

    private fun encrypt(name: String, value: JSONObject): JSONObject {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
        return VaultFormat.envelope(
            Base64.encodeToString(cipher.iv, Base64.NO_WRAP),
            Base64.encodeToString(
                cipher.doFinal(value.toString().toByteArray(Charsets.UTF_8)),
                Base64.NO_WRAP,
            ),
        )
    }

    /** Validate every format fence before any deletion, new key or document write. */
    // KTX edit(commit = true) discards the Boolean commit result; migration must
    // report failed persistence and must not cache an uncommitted format marker.
    @SuppressLint("UseKtx")
    private fun prepare(): android.content.SharedPreferences {
        val preferences = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
        val records =
            preferences.all.mapValues { (name, raw) ->
                require(raw is String) { "$name: unsupported vault value type; storage unchanged" }
                raw
            }
        if (records.containsKey(VaultFormat.MARKER)) {
            // SharedPreferences already owns the immutable strings. Revalidate only
            // changed envelopes, not every large cached transcript on every draft read.
            VaultFormat.validateCurrent(records, validated[preferences] ?: emptyMap())
            validated[preferences] = records
        } else {
            val migrated =
                if (records.isEmpty()) mapOf(VaultFormat.MARKER to VaultFormat.marker())
                else BridgeVaultMigration.plan(records, ::decrypt, ::encrypt)
            val edit = preferences.edit().clear()
            migrated.forEach { (name, value) -> edit.putString(name, value) }
            check(edit.commit()) { "Lokale Formatmigration konnte nicht gespeichert werden" }
            validated[preferences] = migrated
        }
        return preferences
    }

    override fun get(name: String): JSONObject? =
        synchronized(Vault::class.java) {
            require(name != VaultFormat.MARKER) { "Reserved vault record name" }
            val saved = prepare().getString(name, null) ?: return null
            val envelope = JSONObject(saved)
            VaultFormat.validateEnvelope(name, envelope)
            decrypt(name, envelope)
        }

    override fun put(name: String, value: JSONObject?) {
        synchronized(Vault::class.java) {
            require(name != VaultFormat.MARKER) { "Reserved vault record name" }
            val preferences = prepare()
            // A corrupt target must not be overwritten or deleted after a failed read.
            preferences.getString(name, null)?.let { decrypt(name, JSONObject(it)) }
            val edit = preferences.edit()
            if (value == null) {
                if (!edit.remove(name).commit()) throw Exception("Lokales Speichern fehlgeschlagen")
                return
            }
            val envelope = encrypt(name, value)
            if (!edit.putString(name, envelope.toString()).commit()) {
                throw Exception("Lokales Speichern fehlgeschlagen")
            }
        }
    }

    private companion object {
        const val ALIAS = "yoloforge.device"
        val validated =
            java.util.WeakHashMap<android.content.SharedPreferences, Map<String, String>>()
    }
}
