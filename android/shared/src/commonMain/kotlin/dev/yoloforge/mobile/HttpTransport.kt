package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.HttpClientConfig
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.timeout
import io.ktor.client.request.prepareRequest
import io.ktor.client.request.setBody
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.http.ContentType
import io.ktor.http.HttpMethod
import io.ktor.http.contentType
import io.ktor.utils.io.readAvailable
import kotlinx.io.Buffer
import kotlinx.io.readByteArray

/** Shared transport configuration. Callers own credentials, status and redirect decisions. */
fun HttpClientConfig<*>.configureTransport() {
    followRedirects = false
    expectSuccess = false
    install(HttpTimeout)
}

/** Scope every response, including errors and long-lived streams, to the calling coroutine. */
suspend fun <T> HttpClient.exchangeHttp(
    url: String,
    method: String = "GET",
    headers: Map<String, String>,
    json: String? = null,
    connectMillis: Long = 10_000,
    socketMillis: Long = 20_000,
    consume: suspend (HttpResponse) -> T,
): T =
    prepareRequest(url) {
            this.method = HttpMethod.parse(method)
            headers.forEach { (name, value) -> this.headers.append(name, value) }
            timeout {
                connectTimeoutMillis = connectMillis
                socketTimeoutMillis = socketMillis
            }
            if (json != null) {
                contentType(ContentType.Application.Json)
                setBody(json.encodeToByteArray())
            }
        }
        .execute(consume)

suspend fun HttpResponse.readBytesLimited(maximum: Int?): ByteArray {
    val channel = bodyAsChannel()
    val output = Buffer()
    val chunk = ByteArray(8192)
    while (true) {
        val count = channel.readAvailable(chunk)
        if (count == -1) {
            channel.closedCause?.let { throw it }
            return output.readByteArray()
        }
        if (maximum != null && output.size + count > maximum)
            throw Exception("Groessenlimit ueberschritten")
        output.write(chunk, 0, count)
    }
}
