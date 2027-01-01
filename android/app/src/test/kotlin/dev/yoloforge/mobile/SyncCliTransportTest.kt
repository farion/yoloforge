package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.MockEngineConfig
import io.ktor.client.engine.mock.respond
import io.ktor.client.plugins.HttpTimeoutCapability
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class SyncCliTransportTest {
    @Test
    fun requestTransportAllowsTwelveSecondLongPollWithoutStatusReads() = runTest {
        val entered = CompletableDeferred<Unit>()
        val engine =
            MockEngine(
                MockEngineConfig().apply {
                    dispatcher = StandardTestDispatcher(testScheduler)
                    addHandler {
                        entered.complete(Unit)
                        delay(12000)
                        respond("""{"cursor":18446744073709551615,"lines":[],"truncated":false}""")
                    }
                }
            )
        HttpClient(engine) { configureTransport() }
            .use { client ->
                // This is the blocking transport used by Api.request, including its coroutine
                // bridge.
                val transport = ApiHttp("https://8.8.8.8", "token", client)
                val pending =
                    async(Dispatchers.IO) {
                        transport.exchange("GET", "/v1/projects/project/sync-cli?after=8", null) {
                            SyncCliBatch.decode(it)
                        }
                    }
                entered.await()
                advanceTimeBy(11999)
                runCurrent()
                assertFalse(pending.isCompleted)
                advanceTimeBy(1)
                runCurrent()
                assertEquals(ULong.MAX_VALUE, pending.await().cursor)
                assertEquals(1, engine.requestHistory.size)
                val request = engine.requestHistory.single()
                assertEquals("/v1/projects/project/sync-cli", request.url.encodedPath)
                assertEquals("8", request.url.parameters["after"])
                val timeouts = requireNotNull(request.getCapabilityOrNull(HttpTimeoutCapability))
                assertEquals(20000L, timeouts.socketTimeoutMillis)
                assertTrue(
                    timeouts.requestTimeoutMillis == null || timeouts.requestTimeoutMillis!! > 12000
                )
            }
    }
}
