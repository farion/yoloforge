package dev.yoloforge.mobile

import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import org.json.JSONObject
import org.json.JSONTokener

/** Existing HTTP/protocol contract. No UI, navigation or storage ownership. */
internal class ApiHttp(private val base: String, private val token: String?) {
    @Volatile private var pingMillis = -1L

    private data class IntentResponse(val tag: String, val json: String)

    private val intentDocuments by lazy {
        object : android.util.LruCache<String, IntentResponse>(16 * 1024 * 1024) {
            override fun sizeOf(key: String, value: IntentResponse) = value.json.length * 2
        }
    }

    fun open(path: String): HttpURLConnection {
        val connection = URI(base + path).toURL().openConnection() as HttpURLConnection
        connection.instanceFollowRedirects = false
        connection.connectTimeout = 10_000
        connection.readTimeout = 20_000
        connection.setRequestProperty("x-factory-protocol", Api.PROTOCOL_VERSION.toString())
        connection.setRequestProperty("x-factory-client-id", Api.CLIENT_ID)
        connection.setRequestProperty("x-factory-client-kind", "android")
        connection.setRequestProperty("x-factory-client-version", BuildConfig.VERSION_NAME)
        if (pingMillis >= 0)
            connection.setRequestProperty("x-factory-ping-ms", pingMillis.toString())
        if (FactoryRoute.internet(base))
            connection.setRequestProperty("x-factory-client-internet", "true")
        if (token != null) connection.setRequestProperty("Authorization", "Bearer $token")
        NavigationLoad.opened(connection)
        return connection
    }

    fun healthStatus(path: String): Int {
        val connection = open(path)
        try {
            connection.connectTimeout = 3_000
            connection.readTimeout = 3_000
            val started = System.nanoTime()
            val status = connection.responseCode
            if (status == 200)
                pingMillis = ((System.nanoTime() - started) / 1_000_000).coerceIn(1, 60_000)
            return status
        } finally {
            NavigationLoad.closed(connection)
            connection.disconnect()
        }
    }

    fun exchange(method: String, path: String, body: Any?): Any {
        val connection = open(path)
        try {
            connection.requestMethod = method
            val complete =
                method == "GET" &&
                    path.matches(Regex("/v1/desktop/intents/[^/?]+/context\\?complete=true"))
            val cached = if (complete) intentDocuments.get(path) else null
            if (cached != null) connection.setRequestProperty("If-None-Match", cached.tag)
            if (body != null) {
                val bytes =
                    (if (body is String) JSONObject.quote(body) else body.toString()).toByteArray(
                        Charsets.UTF_8
                    )
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.setFixedLengthStreamingMode(bytes.size)
                connection.outputStream.use { it.write(bytes) }
            }
            val status = connection.responseCode
            if (status == HttpURLConnection.HTTP_NOT_MODIFIED && cached != null) {
                return JSONTokener(cached.json).nextValue()
            }
            if (status !in 200..299) {
                if (status == 404 && path == Api.VIEW_PATH && body is JSONObject) {
                    throw connection.errorStream?.use { viewNotFound(body, it) }
                        ?: Api.HttpFailure(status)
                }
                val projectUsage =
                    method == "GET" && path.matches(Regex("/v1/projects/[^/?]+/usage"))
                if (showServerDetail(method, path, status, projectUsage)) {
                    var detail = ""
                    try {
                        connection.errorStream?.use {
                            detail =
                                JSONObject(String(read(it, 4096), Charsets.UTF_8))
                                    .optString("message")
                        }
                    } catch (_: Exception) {
                        // Keep the original HTTP failure.
                    }
                    if (detail.isNotBlank()) {
                        throw Api.HttpFailure(
                            status,
                            if (projectUsage) "Factory HTTP $status: $detail" else detail,
                        )
                    }
                }
                throw Api.HttpFailure(status)
            }
            val limit = responseLimit(path, body)
            return connection.inputStream.use {
                val json = String(read(it, limit), Charsets.UTF_8)
                val parsed = JSONTokener(json).nextValue()
                if (complete)
                    connection.getHeaderField("ETag")?.let { tag ->
                        if (json.length <= intentDocuments.maxSize() / 2)
                            intentDocuments.put(path, IntentResponse(tag, json))
                    }
                parsed
            }
        } finally {
            NavigationLoad.closed(connection)
            connection.disconnect()
        }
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
        fun viewNotFound(query: JSONObject, input: InputStream): Api.HttpFailure {
            val id = query.opt("direct") as? String
            if (
                query.optString("view") == "intent" &&
                    query.isNull("intent") &&
                    query.isNull("session") &&
                    !id.isNullOrBlank()
            ) {
                val error =
                    runCatching { JSONObject(String(read(input, 4096), Charsets.UTF_8)) }
                        .getOrNull()
                if (
                    error?.optString("code") == "not_found" &&
                        error.opt("message") is String &&
                        !(error.opt("request_id") as? String).isNullOrBlank()
                ) {
                    return Api.MissingChat(id)
                }
            }
            return Api.HttpFailure(404)
        }

        internal fun responseLimit(path: String, body: Any?): Int? =
            if (path.matches(Regex("/v1/desktop/intents/[^/?]+/context\\?complete=true"))) null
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
