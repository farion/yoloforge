package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.HttpTimeoutCapability
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import java.io.IOException
import javax.net.ssl.SSLHandshakeException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class ApiPublicTransportTest {
    private val source = "https://github.com/download"

    @Test
    fun onlyFactoryRequestsCarryCredentialsRouteAndPingOnSharedClient() {
        val engine = MockEngine { request ->
            when (request.url.host) {
                "github.com" ->
                    respond(
                        "",
                        HttpStatusCode.Found,
                        headersOf(
                            "Location",
                            "https://release-assets.githubusercontent.com/file?key=a%2Bb",
                        ),
                    )
                else -> respond("{}")
            }
        }
        HttpClient(engine) { configureTransport() }
            .use { client ->
                val factory = ApiHttp("https://8.8.8.8", "secret", client)
                assertEquals(200, factory.healthStatus("/v1/health"))
                factory.exchange("GET", "/v1/status", null) { it }
                runBlocking { factory.events(8) { true } }
                assertEquals("{}", Updates.download(source, 2, client).decodeToString())
                val requests = engine.requestHistory
                assertEquals(5, requests.size)
                assertEquals(
                    "https://release-assets.githubusercontent.com/file?key=a%2Bb",
                    requests.last().url.toString(),
                )
                for (request in requests.take(3)) {
                    assertEquals("true", request.headers["x-factory-client-internet"])
                    assertEquals("Bearer secret", request.headers["Authorization"])
                }
                assertNotNull(requests[1].headers["x-factory-ping-ms"])
                for (request in requests.drop(3)) {
                    assertEquals("YoloForge-Android", request.headers["User-Agent"])
                    assertNull(request.headers["Authorization"])
                    assertNull(request.headers["Last-Event-ID"])
                    assertFalse(request.headers.names().any { it.startsWith("x-factory-", true) })
                }
                val timeouts =
                    requests.map { requireNotNull(it.getCapabilityOrNull(HttpTimeoutCapability)) }
                assertEquals(
                    listOf(3000L, 10000L, 10000L, 10000L, 10000L),
                    timeouts.map { it.connectTimeoutMillis },
                )
                assertEquals(
                    listOf(3000L, 20000L, 60000L, 30000L, 30000L),
                    timeouts.map { it.socketTimeoutMillis },
                )
            }
    }

    @Test
    fun everyUpdateHopChecksDestinationAndLimits() {
        for (target in
            listOf(
                "http://github.com/a",
                "//evil.example/a",
                "https://user@github.com/a",
                "/file#fragment",
                "/cycle",
            )) {
            val engine = MockEngine {
                respond("", HttpStatusCode.TemporaryRedirect, headersOf("Location", target))
            }
            HttpClient(engine) { configureTransport() }
                .use { client ->
                    val error =
                        assertThrows(Exception::class.java) { Updates.download(source, 2, client) }
                    val cycle = target == "/cycle"
                    assertEquals(
                        if (cycle) "Zu viele Downloadumleitungen"
                        else "Unzulaessiges Update-Downloadziel",
                        error.message,
                    )
                    assertEquals(if (cycle) 5 else 1, engine.requestHistory.size)
                }
        }
        val engine = MockEngine { respond("abc") }
        HttpClient(engine) { configureTransport() }
            .use { client ->
                assertEquals(
                    "Groessenlimit ueberschritten",
                    assertThrows(Exception::class.java) { Updates.download(source, 2, client) }
                        .message,
                )
            }
    }

    @Test
    fun tlsFailureIsNeverTransientEvenWithTransportWrapper() {
        val tls = SSLHandshakeException("invalid certificate")
        assertFalse(Api.retrySignIn(tls))
        assertFalse(Api.retrySignIn(IOException(tls)))
        assertTrue(Api.retrySignIn(java.net.SocketTimeoutException()))
    }
}
