package dev.yoloforge.mobile

import android.content.Context
import android.util.Base64
import androidx.test.platform.app.InstrumentationRegistry
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.SecretKey
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

/** Reopens the pre-migration Java Vault envelope using the existing device key. */
class VaultCompatibilityTest {
    @Test
    fun concurrentVaultInstancesShareTheDeviceKeyWithoutReplacingEachOthersRecords() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val prefix = "migration-concurrency:${UUID.randomUUID()}:"
        try {
            withTimeout(10_000) {
                (0 until 8).map { index ->
                    async(Dispatchers.IO) {
                        Vault(context).put("$prefix$index", JSONObject().put("draft", "draft-$index"))
                    }
                }.awaitAll()
                for (index in 0 until 8) {
                    assertEquals("draft-$index", Vault(context).get("$prefix$index")?.getString("draft"))
                }
            }
        } finally {
            for (index in 0 until 8) Vault(context).put("$prefix$index", null)
        }
    }

    @Test
    fun legacyEnvelopeKeepsCredentialsDraftAndRequestIdentityAfterReopening() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val name = "migration-compatibility:${UUID.randomUUID()}"
        val vault = Vault(context)
        val preferences = context.getSharedPreferences("vault", Context.MODE_PRIVATE)
        try {
            // Ensure the existing alias is available without replacing it.
            vault.put(name, JSONObject())
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val key = store.getKey("yoloforge.device", null) as SecretKey
            val legacy = JSONObject()
                .put("credentials", JSONObject().put("base", "https://factory.example").put("token", "fixture"))
                .put("draft", JSONObject().put("prompt", "Nicht verlieren").put("images", org.json.JSONArray()))
                .put("pending", JSONObject().put("body", JSONObject().put("request_id", "send-once")))
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
            val envelope = JSONObject()
                .put("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .put("data", Base64.encodeToString(
                    cipher.doFinal(legacy.toString().toByteArray(Charsets.UTF_8)), Base64.NO_WRAP,
                )).toString()
            assertTrue(preferences.edit().putString(name, envelope).commit())

            val restored = requireNotNull(Vault(context).get(name))
            assertEquals("fixture", restored.getJSONObject("credentials").getString("token"))
            assertEquals("Nicht verlieren", restored.getJSONObject("draft").getString("prompt"))
            assertEquals("send-once", restored.getJSONObject("pending").getJSONObject("body").getString("request_id"))
            assertEquals(envelope, preferences.getString(name, null))
        } finally {
            vault.put(name, null)
        }
    }
}
