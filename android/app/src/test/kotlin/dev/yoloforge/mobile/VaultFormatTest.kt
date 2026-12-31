package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** Pure migration planning: no Android context, keystore, service or database. */
class VaultFormatTest {
    private fun legacy(value: JSONObject): String =
        JSONObject().put("iv", "fixture-iv").put("data", value.toString()).toString()

    private fun plan(records: Map<String, String>): Map<String, String> =
        BridgeVaultMigration.plan(
            records,
            { _, envelope -> JSONObject(envelope.getString("data")) },
            { _, value -> VaultFormat.envelope("fixture-iv", value.toString()) },
        )

    @Test
    fun freshStorageUsesOnlyTheCurrentFormat() {
        val result = plan(emptyMap())
        assertEquals(setOf(VaultFormat.MARKER), result.keys)
        VaultFormat.validateCurrent(result)
    }

    @Test
    fun bridgePreservesCredentialsDraftsAndUnprojectedHistoryButRetiresPendingDelivery() {
        val draft =
            JSONObject().put("prompt", "Nicht verlieren").put("images", org.json.JSONArray())
        val history =
            JSONObject("""{"messages":[{"future_native_data":{"text":"verbatim","value":42}}]}""")
        val pending =
            JSONObject(
                """{"body":{"request_id":"send-once"},"following":[{"body":{"prompt":"second"}}]}"""
            )
        val original =
            mapOf(
                "credentials" to
                    legacy(
                        JSONObject().put("base", "https://factory.example").put("token", "fixture")
                    ),
                "draft:factory:project" to legacy(draft),
                "history:factory:session" to legacy(history),
                "pending" to legacy(pending),
                "language" to legacy(JSONObject().put("value", "de")),
            )
        val immutableInput = original.toMap()
        val result = plan(original)
        VaultFormat.validateCurrent(result)
        assertEquals(immutableInput, original)
        assertFalse(result.containsKey("pending"))
        for ((key, expected) in
            mapOf(
                "draft:factory:project" to draft,
                "history:factory:session" to history,
                BridgeVaultMigration.RETIRED_PENDING to pending,
            )) {
            val stored = JSONObject(result.getValue(key))
            assertEquals(expected.toString(), JSONObject(stored.getString("data")).toString())
        }
        assertEquals(
            "fixture",
            JSONObject(JSONObject(result.getValue("credentials")).getString("data"))
                .getString("token"),
        )
    }

    @Test
    fun unknownOrFutureFormatsAreRejectedBeforeAnyEncryptionOrPlanPublication() {
        for (invalid in
            listOf(
                """{"iv":"x","data":"{}","unknown_history":[]}""",
                """{"format":"yoloforge-vault","version":2,"iv":"x","data":"{}"}""",
                """{"iv":42,"data":"{}"}""",
            )) {
            var encrypted = 0
            val input =
                mapOf("draft" to legacy(JSONObject().put("prompt", "keep")), "bad" to invalid)
            assertThrows(IllegalArgumentException::class.java) {
                BridgeVaultMigration.plan(
                    input,
                    { _, envelope -> JSONObject(envelope.getString("data")) },
                    { _, value ->
                        encrypted++
                        VaultFormat.envelope("iv", value.toString())
                    },
                )
            }
            assertEquals(0, encrypted)
            assertEquals(invalid, input["bad"])
        }
    }

    @Test
    fun currentMarkerAndEveryEnvelopeAreVersionFencedEvenBeforeUnrelatedWrites() {
        val current = plan(mapOf("draft" to legacy(JSONObject().put("prompt", "keep"))))
        for (field in listOf("version", "format", "unknown")) {
            val damaged = JSONObject(current.getValue("draft"))
            when (field) {
                "version" -> damaged.put(field, 2)
                "format" -> damaged.put(field, "different")
                else -> damaged.put(field, JSONObject.NULL)
            }
            assertThrows(IllegalArgumentException::class.java) {
                VaultFormat.validateCurrent(current + ("draft" to damaged.toString()))
            }
        }
        assertThrows(IllegalArgumentException::class.java) {
            VaultFormat.validateCurrent(
                current + (VaultFormat.MARKER to """{"format":"yoloforge-vault","version":2}""")
            )
        }
        assertThrows(IllegalArgumentException::class.java) { plan(current) }
        assertThrows(IllegalArgumentException::class.java) {
            VaultFormat.validateCurrent(current - VaultFormat.MARKER)
        }
    }

    @Test
    fun decryptionFailurePublishesNoPartialMigration() {
        var encrypted = 0
        assertThrows(IllegalStateException::class.java) {
            BridgeVaultMigration.plan(
                mapOf("good" to legacy(JSONObject()), "broken" to legacy(JSONObject())),
                { name, _ ->
                    check(name != "broken") { "damaged ciphertext" }
                    JSONObject()
                },
                { _, value ->
                    encrypted++
                    VaultFormat.envelope("iv", value.toString())
                },
            )
        }
        assertEquals(0, encrypted)
    }
}
