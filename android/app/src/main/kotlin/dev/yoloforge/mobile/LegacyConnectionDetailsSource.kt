package dev.yoloforge.mobile

import kotlinx.coroutines.CancellationException
import org.json.JSONObject

/** JSON and encrypted local storage are confined to this interoperability boundary. */
internal class LegacyConnectionDetailsSource(
    override val endpoint: String,
    private val pendingRecord: () -> JSONObject?,
    private val roleRequest: () -> String,
    private val clock: () -> Long = { System.nanoTime() / 1_000_000 },
) : ConnectionDetailsSource {
    constructor(
        client: Api,
        vault: Vault,
    ) : this(client.base, { vault.get("pending") }, detachedRoleReader(client))

    private var role: String? = null
    private var nextRoleRead = Long.MIN_VALUE

    override fun read(): ConnectionDetails {
        val pending =
            try {
                val record = pendingRecord()
                if (record != null && record.optString("base") == endpoint) 1 else 0
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (interrupted: InterruptedException) {
                Thread.currentThread().interrupt()
                throw interrupted
            } catch (_: Exception) {
                null
            }
        val now = clock()
        if (now >= nextRoleRead) {
            nextRoleRead = now + 60_000
            try {
                role = roleRequest().takeIf { it.isNotEmpty() }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (interrupted: InterruptedException) {
                Thread.currentThread().interrupt()
                throw interrupted
            } catch (_: Exception) {
                // Optional access detail; neither connection nor message delivery depends on it.
            }
        }
        return ConnectionDetails(pending, role)
    }

    companion object {
        private fun detachedRoleReader(client: Api): () -> String {
            val detached = client.withoutDiagnostics()
            return { detached.request("GET", "/v1/me", null).optString("role") }
        }
    }
}
