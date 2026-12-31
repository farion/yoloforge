package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.statement.HttpResponse
import java.io.ByteArrayOutputStream
import java.io.InputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.json.JSONObject

/** Existing HTTP/protocol contract. No UI, navigation or storage ownership. */
internal class ApiHttp(
    private val base: String,
    private val token: String?,
    private val client: HttpClient = androidHttp,
) {
    @Volatile private var pingMillis = -1L

    private data class IntentResponse(val tag: String, val json: String)

    private val intentDocuments by lazy {
        object : android.util.LruCache<String, IntentResponse>(16 * 1024 * 1024) {
            override fun sizeOf(key: String, value: IntentResponse) = value.json.length * 2
        }
    }

    private fun factoryHeaders() = buildMap {
        put("x-factory-protocol", Api.PROTOCOL_VERSION.toString())
        put("x-factory-client-id", Api.CLIENT_ID)
        put("x-factory-client-kind", "android")
        put("x-factory-client-version", BuildConfig.VERSION_NAME)
        if (pingMillis >= 0) put("x-factory-ping-ms", pingMillis.toString())
        if (FactoryRoute.internet(base)) put("x-factory-client-internet", "true")
        if (token != null) put("Authorization", "Bearer $token")
    }

    suspend fun events(cursor: Long, consume: suspend (HttpResponse) -> Boolean) =
        client.exchangeHttp(
            "$base/v1/desktop/events/stream",
            headers = factoryHeaders() + ("Last-Event-ID" to cursor.toString()),
            socketMillis = 60_000,
            consume = consume,
        )

    fun healthStatus(path: String): Int = runBlocking {
        val headers = factoryHeaders()
        NavigationLoad.checkActive()
        val started = System.nanoTime()
        client.exchangeHttp(
            base + path,
            headers = headers,
            connectMillis = 3000,
            socketMillis = 3000,
        ) {
            val status = it.status.value
            if (status == 200)
                pingMillis = ((System.nanoTime() - started) / 1_000_000).coerceIn(1, 60_000)
            // Only the headers matter. Stop the engine reader even if the body stalls.
            it.cancel()
            status
        }
    }

    fun <T> exchange(method: String, path: String, body: Any?, decode: (String) -> T): T =
        runBlocking {
            require(path.startsWith('/'))
            val complete = method == "GET" && completePath.matches(path)
            val cached = if (complete) intentDocuments.get(path) else null
            val headers = factoryHeaders().toMutableMap()
            if (cached != null) headers["If-None-Match"] = cached.tag
            val payload = if (body is String) JSONObject.quote(body) else body?.toString()
            NavigationLoad.checkActive()
            client.exchangeHttp(base + path, method, headers, payload) { response ->
                val status = response.status.value
                if (status == 304 && cached != null) return@exchangeHttp decode(cached.json)
                if (status !in 200..299) throw failure(response, method, path, body)
                val json = response.readBytesLimited(responseLimit(path, body)).decodeToString()
                val parsed = decode(json)
                if (complete) {
                    val tag = response.headers["ETag"]
                    if (tag != null && json.length <= intentDocuments.maxSize() / 2)
                        intentDocuments.put(path, IntentResponse(tag, json))
                    else intentDocuments.remove(path)
                }
                parsed
            }
        }

    private suspend fun failure(
        response: HttpResponse,
        method: String,
        path: String,
        body: Any?,
    ): Api.HttpFailure {
        val status = response.status.value
        val usage = method == "GET" && path.matches(Regex("/v1/projects/[^/?]+/usage"))
        val missingView = status == 404 && path == Api.VIEW_PATH && body is JSONObject
        if (missingView || showServerDetail(method, path, status, usage)) {
            val error =
                try {
                    JSONObject(response.readBytesLimited(4096).decodeToString())
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    return Api.HttpFailure(status)
                }
            if (missingView) return viewNotFound(body, error)
            val detail = error.optString("message")
            if (detail.isNotBlank())
                return Api.HttpFailure(
                    status,
                    if (usage) "Factory HTTP $status: $detail" else detail,
                )
        }
        return Api.HttpFailure(status)
    }

    private fun showServerDetail(
        method: String,
        path: String,
        status: Int,
        usage: Boolean,
    ): Boolean =
        usage ||
            method == "POST" && path.matches(Regex("/v1/directs/[^/?]+/prompt")) ||
            (status == 400 || status == 409) &&
                method == "POST" &&
                (path.matches(Regex("/v1/commands/[^/]+/(queued|manual)-prompt")) ||
                    path.matches(Regex("/v1/projects/[^/]+/releases")) ||
                    ProjectEngineer.openRequest(method, path))

    companion object {
        private val completePath = Regex("/v1/desktop/intents/[^/?]+/context\\?complete=true")

        private fun viewNotFound(query: JSONObject, error: JSONObject): Api.HttpFailure {
            val id = query.opt("direct") as? String
            if (
                query.optString("view") == "intent" &&
                    query.isNull("intent") &&
                    query.isNull("session") &&
                    !id.isNullOrBlank()
            ) {
                if (
                    error.optString("code") == "not_found" &&
                        error.opt("message") is String &&
                        !(error.opt("request_id") as? String).isNullOrBlank()
                ) {
                    return Api.MissingChat(id)
                }
            }
            return Api.HttpFailure(404)
        }

        internal fun responseLimit(path: String, body: Any?): Int? =
            if (completePath.matches(path)) null
            else if (path != Api.VIEW_PATH) 16 * 1024 * 1024
            else if ((body as? JSONObject)?.optString("view") == "overview") null else 200_000

        fun read(input: InputStream, maximum: Int?): ByteArray {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count == -1) return out.toByteArray()
                if (maximum != null && out.size().toLong() + count > maximum)
                    throw Exception("Groessenlimit ueberschritten")
                out.write(buffer, 0, count)
            }
        }
    }
}
