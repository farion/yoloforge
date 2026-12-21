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

    fun open(path: String): HttpURLConnection {
        val connection = URI(base + path).toURL().openConnection() as HttpURLConnection
        connection.instanceFollowRedirects = false
        connection.connectTimeout = 10_000
        connection.readTimeout = 20_000
        connection.setRequestProperty("x-factory-protocol", Api.PROTOCOL_VERSION.toString())
        connection.setRequestProperty("x-factory-client-id", Api.CLIENT_ID)
        connection.setRequestProperty("x-factory-client-kind", "android")
        connection.setRequestProperty("x-factory-client-version", BuildConfig.VERSION_NAME)
        if (pingMillis >= 0) connection.setRequestProperty("x-factory-ping-ms", pingMillis.toString())
        if (FactoryRoute.internet(base)) connection.setRequestProperty("x-factory-client-internet", "true")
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
            if (status == 200) pingMillis = ((System.nanoTime() - started) / 1_000_000).coerceIn(1, 60_000)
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
            if (body != null) {
                val bytes = (if (body is String) JSONObject.quote(body) else body.toString()).toByteArray(Charsets.UTF_8)
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.setFixedLengthStreamingMode(bytes.size)
                connection.outputStream.use { it.write(bytes) }
            }
            val status = connection.responseCode
            if (status !in 200..299) {
                if (status == 404 && method == "GET" && path.matches(Regex("/v1/tasks/[^/?]+/settings"))) {
                    try {
                        connection.errorStream?.use {
                            if (Api.missingIntentSettingsRoute(String(read(it, 4096), Charsets.UTF_8))) return JSONObject.NULL
                        }
                    } catch (_: Exception) {
                        // Keep the original HTTP failure.
                    }
                }
                val projectUsage = method == "GET" && path.matches(Regex("/v1/projects/[^/?]+/usage"))
                if (showServerDetail(method, path, status, projectUsage)) {
                    var detail = ""
                    try {
                        connection.errorStream?.use {
                            detail = JSONObject(String(read(it, 4096), Charsets.UTF_8)).optString("message")
                        }
                    } catch (_: Exception) {
                        // Keep the original HTTP failure.
                    }
                    if (detail.isNotBlank()) {
                        throw Api.HttpFailure(status, if (projectUsage) "Factory HTTP $status: $detail" else detail)
                    }
                }
                throw Api.HttpFailure(status)
            }
            val limit = if (path == Api.VIEW_PATH) 200_000 else 16 * 1024 * 1024
            return connection.inputStream.use {
                JSONTokener(String(read(it, limit), Charsets.UTF_8)).nextValue()
            }
        } finally {
            NavigationLoad.closed(connection)
            connection.disconnect()
        }
    }

    private fun showServerDetail(method: String, path: String, status: Int, usage: Boolean): Boolean =
        usage || method == "POST" && path.matches(Regex("/v1/directs/[^/?]+/prompt")) ||
            (status == 400 || status == 409) && method == "POST" &&
            (path.matches(Regex("/v1/commands/[^/]+/(queued|manual)-prompt")) ||
                path.matches(Regex("/v1/projects/[^/]+/releases")) ||
                ProjectEngineer.openRequest(method, path))

    companion object {
        fun read(input: InputStream, maximum: Int): ByteArray {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count == -1) return out.toByteArray()
                if (out.size().toLong() + count > maximum) throw Exception("Groessenlimit ueberschritten")
                out.write(buffer, 0, count)
            }
        }
    }
}
