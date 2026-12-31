package dev.yoloforge.mobile

import java.lang.ref.WeakReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

/** JSON and encrypted local storage are confined to this interoperability boundary. */
internal class LegacyConnectionDetailsSource(
    override val endpoint: String,
    private val pendingRecord: () -> JSONObject?,
    private val roleRequest: () -> String,
    private val clock: () -> Long = { System.nanoTime() / 1_000_000 },
    private val client: WeakReference<Api>? = null,
) : ConnectionDetailsSource<Api> {
    constructor(
        client: Api,
        vault: Vault,
    ) : this(
        client.base,
        { vault.get("pending") },
        detachedRoleReader(client),
        client = WeakReference(client),
    )

    // The original client's diagnostic callback belongs to an Activity.
    override val session: Api?
        get() = client?.get()

    private var role: String? = null
    private var nextRoleRead = Long.MIN_VALUE

    override suspend fun load(): ConnectionDetails {
        val pending =
            optional<Int?>(null) {
                val record = pendingRecord()
                if (record != null && record.optString("base") == endpoint) 1 else 0
            }
        val now = clock()
        if (now >= nextRoleRead) {
            // Only commit the cache after returning to the active caller's dispatcher.
            role = optional(role) { roleRequest().takeIf { it.isNotEmpty() } }
            nextRoleRead = now + 60_000
        }
        return ConnectionDetails(pending, role)
    }

    private suspend fun <T> optional(fallback: T, read: () -> T): T =
        runInterruptible(Dispatchers.IO) {
            try {
                read()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (interrupted: InterruptedException) {
                throw interrupted
            } catch (_: Exception) {
                fallback
            }
        }

    companion object {
        private fun detachedRoleReader(client: Api): () -> String {
            val detached = client.withoutDiagnostics()
            return { detached.request("GET", "/v1/me", null).optString("role") }
        }
    }
}
