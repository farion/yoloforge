package dev.yoloforge.mobile

import android.content.Context
import android.util.Base64
import androidx.test.platform.app.InstrumentationRegistry
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.SecretKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/**
 * Imports the bridge envelope using the existing device key, then reads only the current format.
 */
class VaultCompatibilityTest {
    @Test
    fun failedReadCannotBeReplacedByCallerDefaultObject() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val preferencesName = "vault-caller-default-test:${UUID.randomUUID()}"
        val preferences = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
        val vault = Vault(context, preferencesName)
        try {
            vault.put("draft", JSONObject().put("prompt", "preserve original"))
            val damaged = JSONObject(preferences.getString("draft", null)!!).put("data", "damaged")
            assertTrue(preferences.edit().putString("draft", damaged.toString()).commit())
            val original = preferences.all.toMap()
            assertThrows(Exception::class.java) { vault.get("draft") }
            // Mirrors callers that recover their visible editor with empty defaults.
            assertThrows(Exception::class.java) {
                vault.put("draft", JSONObject().put("prompt", ""))
            }
            assertEquals(original, preferences.all)
        } finally {
            context.deleteSharedPreferences(preferencesName)
        }
    }

    @Test
    fun importedPendingIsOnlyHistoryAndFutureVersionStopsAllPreferenceChanges() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val preferencesName = "vault-bridge-pending-test:${UUID.randomUUID()}"
        val preferences = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
        val vault = Vault(context, preferencesName)
        try {
            val pending = JSONObject().put("body", JSONObject().put("request_id", "do-not-replay"))
            vault.put("pending", pending)
            // Same device key and AAD as 0.2.142, but without the new format header.
            val legacy = JSONObject(preferences.getString("pending", null)!!)
            legacy.remove("format")
            legacy.remove("version")
            assertTrue(
                preferences
                    .edit()
                    .remove(VaultFormat.MARKER)
                    .putString("pending", legacy.toString())
                    .commit()
            )

            assertNull(Vault(context, preferencesName).get("pending"))
            assertEquals(
                "do-not-replay",
                vault
                    .get(BridgeVaultMigration.RETIRED_PENDING)
                    ?.getJSONObject("body")
                    ?.getString("request_id"),
            )
            val future = JSONObject(VaultFormat.marker()).put("version", 2)
            assertTrue(preferences.edit().putString(VaultFormat.MARKER, future.toString()).commit())
            val original = preferences.all.toMap()
            assertThrows(IllegalArgumentException::class.java) {
                vault.put("new-draft", JSONObject())
            }
            assertThrows(IllegalArgumentException::class.java) {
                vault.put(BridgeVaultMigration.RETIRED_PENDING, null)
            }
            assertEquals(original, preferences.all)
        } finally {
            context.deleteSharedPreferences(preferencesName)
        }
    }

    @Test
    fun concurrentVaultInstancesShareTheDeviceKeyWithoutReplacingEachOthersRecords() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val prefix = "migration-concurrency:${UUID.randomUUID()}:"
        try {
            withTimeout(10_000) {
                (0 until 8)
                    .map { index ->
                        async(Dispatchers.IO) {
                            Vault(context)
                                .put("$prefix$index", JSONObject().put("draft", "draft-$index"))
                        }
                    }
                    .awaitAll()
                for (index in 0 until 8) {
                    assertEquals(
                        "draft-$index",
                        Vault(context).get("$prefix$index")?.getString("draft"),
                    )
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
        val preferencesName = "vault-bridge-test:${UUID.randomUUID()}"
        val vault = Vault(context, preferencesName)
        val preferences = context.getSharedPreferences(preferencesName, Context.MODE_PRIVATE)
        try {
            // Ensure the existing alias is available without replacing it.
            vault.put(name, JSONObject())
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val key = store.getKey("yoloforge.device", null) as SecretKey
            val legacy =
                JSONObject()
                    .put(
                        "credentials",
                        JSONObject().put("base", "https://factory.example").put("token", "fixture"),
                    )
                    .put(
                        "draft",
                        JSONObject()
                            .put("prompt", "Nicht verlieren")
                            .put("images", org.json.JSONArray()),
                    )
                    .put(
                        "pending",
                        JSONObject().put("body", JSONObject().put("request_id", "send-once")),
                    )
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            cipher.updateAAD(name.toByteArray(Charsets.UTF_8))
            val envelope =
                JSONObject()
                    .put("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                    .put(
                        "data",
                        Base64.encodeToString(
                            cipher.doFinal(legacy.toString().toByteArray(Charsets.UTF_8)),
                            Base64.NO_WRAP,
                        ),
                    )
                    .toString()
            assertTrue(
                preferences.edit().remove(VaultFormat.MARKER).putString(name, envelope).commit()
            )

            val restored = requireNotNull(Vault(context, preferencesName).get(name))
            assertEquals("fixture", restored.getJSONObject("credentials").getString("token"))
            assertEquals("Nicht verlieren", restored.getJSONObject("draft").getString("prompt"))
            assertEquals(
                "send-once",
                restored.getJSONObject("pending").getJSONObject("body").getString("request_id"),
            )
            assertNotEquals(envelope, preferences.getString(name, null))
            VaultFormat.validateMarker(
                requireNotNull(preferences.getString(VaultFormat.MARKER, null))
            )
            VaultFormat.validateEnvelope(name, JSONObject(preferences.getString(name, null)!!))
            assertEquals(restored.toString(), Vault(context, preferencesName).get(name)?.toString())
        } finally {
            context.deleteSharedPreferences(preferencesName)
        }
    }
}
