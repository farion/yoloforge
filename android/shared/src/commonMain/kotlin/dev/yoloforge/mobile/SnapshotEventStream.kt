package dev.yoloforge.mobile

import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.utils.io.ByteReadChannel
import kotlin.concurrent.Volatile
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.serialization.json.JsonObject

/** One foreground subscription. Only complete JSON events advance Last-Event-ID. */
class SnapshotEventStream(
    initialCursor: Long,
    private val changed: () -> Unit,
    private val invalidateModels: () -> Unit,
    private val statisticsChanged: (String) -> Unit,
    private val archiveChanged: (String, String) -> Unit,
    private val releaseChanged: (String) -> Unit,
    private val intentChanged: (String) -> Unit = {},
) {
    @Volatile
    var cursor = initialCursor
        private set

    @Volatile
    var connected = false
        private set

    suspend fun listen(open: suspend (Long, suspend (HttpResponse) -> Boolean) -> Boolean) {
        var reconnect = false
        var retryDelay = 1_000L
        while (currentCoroutineContext().isActive) {
            try {
                val retry =
                    open(cursor) { response ->
                        currentCoroutineContext().ensureActive()
                        when (response.status.value) {
                            401,
                            403,
                            404,
                            405 -> {
                                response.cancel()
                                return@open false
                            }
                            200 -> Unit
                            else -> return@open true
                        }
                        connected = true
                        try {
                            retryDelay = 1_000L
                            if (reconnect) {
                                invalidateModels()
                                changed()
                                statisticsChanged("")
                            }
                            reconnect = true
                            consume(response.bodyAsChannel())
                            true
                        } finally {
                            connected = false
                        }
                    }
                if (!retry) return
            } catch (_: Exception) {
                // A failed request can cancel its own channel. Only owner cancellation stops
                // retries.
                currentCoroutineContext().ensureActive()
            }
            delay(retryDelay)
            retryDelay = (retryDelay * 2).coerceAtMost(30_000)
        }
    }

    internal suspend fun consume(channel: ByteReadChannel) {
        SnapshotEventDecoder().read(channel) { event ->
            if (event.sequence <= cursor) return@read
            cursor = event.sequence
            when (event.kind) {
                "archive.updated" ->
                    (event.payload?.get("archive") as? JsonObject)?.let {
                        archiveChanged(event.aggregateId, it.toString())
                    }
                "statistics.updated" -> statisticsChanged(event.aggregateId)
                else -> {
                    if (event.kind.startsWith("models.")) invalidateModels()
                    if (event.kind == "ticket.updated") {
                        (event.payload?.get("intent") as? JsonObject)
                            ?.takeIf { it.text("id") == event.aggregateId }
                            ?.let { intentChanged(it.toString()) }
                    }
                    if (event.kind == "release.started" || event.kind == "release.finished") {
                        (event.payload?.get("release") as? JsonObject)
                            ?.takeIf { it.text("id") == event.aggregateId }
                            ?.let { releaseChanged(it.toString()) }
                    }
                    changed()
                }
            }
        }
    }
}
