package dev.yoloforge.mobile

import androidx.collection.LruCache
import io.ktor.client.HttpClient
import io.ktor.client.statement.HttpResponse
import io.ktor.http.contentLength
import kotlin.concurrent.Volatile
import kotlin.time.TimeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

data class FactoryClientIdentity(val id: String, val kind: String, val version: String)

/** View metadata from the caller's existing object, without parsing the outbound JSON. */
data class FactoryViewRequest(
    val name: String,
    val direct: String?,
    val hasIntentOrSession: Boolean,
)

/** One Factory endpoint and credential scope, using the platform's existing Ktor client. */
class FactoryHttp(
    private val base: String,
    private val token: String?,
    private val identity: FactoryClientIdentity,
    private val client: HttpClient,
    private val isInternetRoute: () -> Boolean,
    private val isProjectOpenRequest: (method: String, path: String) -> Boolean,
) {
    class Failure(
        val status: Int,
        override val message: String = statusMessage(status),
        val missingChat: String? = null,
    ) : Exception(message)

    @Volatile private var pingMillis = -1L

    private data class IntentDocument(val tag: String, val json: String)

    private val intentDocuments by lazy {
        object : LruCache<String, IntentDocument>(DOCUMENT_CACHE_BYTES) {
            override fun sizeOf(key: String, value: IntentDocument) = value.json.length * 2
        }
    }

    private fun headers() = buildMap {
        put("x-factory-protocol", PROTOCOL_VERSION.toString())
        put("x-factory-client-id", identity.id)
        put("x-factory-client-kind", identity.kind)
        put("x-factory-client-version", identity.version)
        val ping = pingMillis
        if (ping >= 0) put("x-factory-ping-ms", ping.toString())
        if (isInternetRoute()) put("x-factory-client-internet", "true")
        if (token != null) put("Authorization", "Bearer $token")
    }

    suspend fun events(cursor: Long, consume: suspend (HttpResponse) -> Boolean): Boolean =
        client.exchangeHttp(
            "$base/v1/desktop/events/stream",
            headers = headers() + ("Last-Event-ID" to cursor.toString()),
            socketMillis = 60_000,
            consume = consume,
        )

    suspend fun healthStatus(): Int {
        val status = probe("/v1/health")
        return if (status == 404 || status == 405) probe("/v1/desktop/clients") else status
    }

    private suspend fun probe(path: String): Int {
        val headers = headers()
        val started = TimeSource.Monotonic.markNow()
        return client.exchangeHttp(
            base + path,
            headers = headers,
            connectMillis = 3_000,
            socketMillis = 3_000,
        ) {
            val status = it.status.value
            if (status == 200)
                pingMillis = started.elapsedNow().inWholeMilliseconds.coerceIn(1, 60_000)
            // Only the headers matter. Stop the engine reader even if the body stalls.
            it.cancel()
            status
        }
    }

    suspend fun <T> exchange(
        method: String,
        path: String,
        json: String? = null,
        view: FactoryViewRequest? = null,
        stream: (suspend (HttpResponse, Int?) -> T)? = null,
        decode: (String) -> T,
    ): T {
        require(path.startsWith('/'))
        val complete = method == "GET" && completePath.matches(path)
        val cached = if (complete) intentDocuments[path] else null
        val headers = headers().toMutableMap()
        if (cached != null) headers["If-None-Match"] = cached.tag
        return client.exchangeHttp(base + path, method, headers, json) { response ->
            val status = response.status.value
            if (status == 304 && cached != null) return@exchangeHttp decode(cached.json)
            if (status !in 200..299) throw failure(response, method, path, view)
            val limit = responseLimit(path, view?.name)
            // Only small, sized, revalidatable documents need a second, immutable copy.
            if (
                stream != null &&
                    (!complete ||
                        response.headers["ETag"] == null ||
                        (response.contentLength() ?: Long.MAX_VALUE) > 1024 * 1024)
            ) {
                if (complete) intentDocuments.remove(path)
                return@exchangeHttp stream(response, limit)
            }
            val text = response.readBytesLimited(limit).decodeToString()
            val parsed = decode(text)
            if (complete) {
                val tag = response.headers["ETag"]
                if (tag != null && text.length <= DOCUMENT_CACHE_BYTES / 2)
                    intentDocuments.put(path, IntentDocument(tag, text))
                else intentDocuments.remove(path)
            }
            parsed
        }
    }

    private suspend fun failure(
        response: HttpResponse,
        method: String,
        path: String,
        view: FactoryViewRequest?,
    ): Failure {
        val status = response.status.value
        val missingView = status == 404 && path == VIEW_PATH && view != null
        val usage = method == "GET" && usagePath.matches(path)
        val showDetail =
            usage ||
                method == "POST" &&
                    (directPromptPath.matches(path) ||
                        (status == 400 || status == 409) &&
                            (commandPromptPath.matches(path) ||
                                releasesPath.matches(path) ||
                                isProjectOpenRequest(method, path)))
        if (!missingView && !showDetail) return Failure(status)
        val error =
            try {
                Json.parseToJsonElement(response.readBytesLimited(4_096).decodeToString())
                    as? JsonObject
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            } ?: return Failure(status)
        if (missingView) {
            val chat =
                view.direct?.takeIf {
                    view.name == "intent" &&
                        !view.hasIntentOrSession &&
                        it.isNotBlank() &&
                        error["code"].stringValue() == "not_found" &&
                        error["message"].stringValue() != null &&
                        !error["request_id"].stringValue().isNullOrBlank()
                }
            return Failure(status, missingChat = chat)
        }
        val detail =
            when (val message = error["message"]) {
                null,
                JsonNull -> ""
                is JsonPrimitive -> message.content
                else -> message.toString()
            }
        if (detail.isBlank()) return Failure(status)
        return Failure(status, if (usage) "Factory HTTP $status: $detail" else detail)
    }

    companion object {
        const val PROTOCOL_VERSION = 2
        const val VIEW_PATH = "/v1/desktop/view"
        private const val DOCUMENT_CACHE_BYTES = 16 * 1024 * 1024
        private val completePath = Regex("/v1/desktop/intents/[^/?]+/context\\?complete=true")
        private val usagePath = Regex("/v1/projects/[^/?]+/usage")
        private val directPromptPath = Regex("/v1/directs/[^/?]+/prompt")
        private val commandPromptPath = Regex("/v1/commands/[^/]+/(queued|manual)-prompt")
        private val releasesPath = Regex("/v1/projects/[^/]+/releases")

        fun responseLimit(path: String, viewName: String?): Int? =
            when {
                completePath.matches(path) -> null
                path != VIEW_PATH -> 16 * 1024 * 1024
                viewName == "overview" -> null
                else -> 200_000
            }

        fun statusMessage(status: Int): String =
            "Factory HTTP $status" + if (status == 401) ": Anmeldung widerrufen/ungueltig" else ""

        fun retrySignInStatus(status: Int): Boolean =
            status == 408 || status == 429 || status in 500..599

        private fun JsonElement?.stringValue(): String? =
            (this as? JsonPrimitive)?.takeIf { it.isString }?.content
    }
}
