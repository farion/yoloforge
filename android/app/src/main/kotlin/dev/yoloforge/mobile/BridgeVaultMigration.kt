package dev.yoloforge.mobile

import org.json.JSONObject

/**
 * Import codec for unversioned 0.2.142+ encrypted records. Remove explicitly after the bridge
 * support window, never based on wall time.
 */
internal object BridgeVaultMigration {
    const val RETIRED_PENDING = "bridge-retired-pending"

    /** Build the entire replacement before the caller performs one atomic preferences commit. */
    fun plan(
        records: Map<String, String>,
        decrypt: (String, JSONObject) -> JSONObject,
        encrypt: (String, JSONObject) -> JSONObject,
    ): Map<String, String> {
        require(!records.containsKey(VaultFormat.MARKER)) {
            "Vault is already versioned; storage unchanged"
        }
        val decoded =
            records
                .mapValues { (name, raw) ->
                    val envelope = JSONObject(raw)
                    require(
                        envelope.keys().asSequence().toSet() == setOf("iv", "data") &&
                            envelope.opt("iv") is String &&
                            envelope.opt("data") is String
                    ) {
                        "$name: unsupported bridge vault envelope; storage unchanged"
                    }
                    decrypt(name, envelope)
                }
                .toMutableMap()
        // Old queued mutations are history, never retry commands against the new server.
        // Re-encrypt under the historical key because that key is authenticated as AAD.
        decoded.remove("pending")?.let { pending ->
            require(!decoded.containsKey(RETIRED_PENDING)) {
                "Bridge delivery history already exists; storage unchanged"
            }
            decoded[RETIRED_PENDING] = pending
        }
        return decoded
            .mapValues { (name, value) -> encrypt(name, value).toString() }
            .plus(VaultFormat.MARKER to VaultFormat.marker())
    }
}
