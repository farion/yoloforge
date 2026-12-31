package dev.yoloforge.mobile

import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiTransportTest {
    @Test
    fun healthFallbackAndPingStayWithAuthenticatedClient() {
        ArchiveHttpFixture().use { http ->
            val health = "/v1/health"
            val clients = "/v1/desktop/clients"
            for (status in listOf(404, 405, 401, 503)) {
                http.reply(health, status, "{}")
                if (status in listOf(404, 405)) http.reply(clients, json = "{}")
                assertEquals(
                    if (status in listOf(404, 405)) 200 else status,
                    http.client.healthStatus(),
                )
            }
            assertEquals(2, http.count(clients))
            val first = http.requests(health).first().headers
            assertEquals("2", first.getFirst("x-factory-protocol"))
            assertEquals(Api.CLIENT_ID, first.getFirst("x-factory-client-id"))
            assertEquals("android", first.getFirst("x-factory-client-kind"))
            assertEquals(BuildConfig.VERSION_NAME, first.getFirst("x-factory-client-version"))
            assertEquals("Bearer fixture", first.getFirst("Authorization"))
            assertNull(first.getFirst("x-factory-client-internet"))
            assertNull(first.getFirst("x-factory-ping-ms"))
            assertTrue(
                http.requests(health).last().headers.getFirst("x-factory-ping-ms").toLong() in
                    1..60000
            )
            Api(http.base, null).healthStatus()
            val anonymous = http.requests(health).last().headers
            assertNull(anonymous.getFirst("Authorization"))
            assertNull(anonymous.getFirst("x-factory-ping-ms"))
        }
    }

    @Test
    fun writesNeverFollowRedirectOrRetryOnBusyServer() {
        ArchiveHttpFixture().use { http ->
            for (status in listOf(307, 503)) {
                val path = "/v1/write/$status"
                http.reply(
                    path,
                    status,
                    "{}",
                    headers = mapOf("Location" to "/target", "Retry-After" to "0"),
                )
                val error =
                    assertThrows(Api.HttpFailure::class.java) {
                        http.client.requestJson("POST", path, "ä\n\"")
                    }
                assertEquals(status, error.status)
                val request = http.requests(path).single()
                assertEquals("POST", request.method)
                assertEquals("application/json", request.headers.getFirst("Content-Type"))
                assertEquals("\"ä\\n\\\"\"", request.body)
                assertEquals(0, http.count("/target"))
            }
        }
    }

    @Test
    fun droppedWriteResponseNeverReplaysTheMutation() {
        ArchiveHttpFixture().use { http ->
            for (method in listOf("POST", "PATCH", "DELETE")) {
                val path = "/v1/write/$method"
                http.respond(path) { it.close() }
                assertThrows(IOException::class.java) {
                    http.client.request(method, path, if (method == "POST") null else JSONObject())
                }
                assertEquals(method, http.requests(path).single().method)
            }
        }
    }

    @Test
    fun rejectedChunkedBodyDoesNotWaitForEndOfStream() =
        withOpenBody(Api.VIEW_PATH, 200_001) { api ->
            val failure =
                assertThrows(Exception::class.java) {
                    api.request("POST", Api.VIEW_PATH, JSONObject().put("view", "intent"))
                }
            assertEquals("Groessenlimit ueberschritten", failure.message)
        }

    @Test
    fun healthStatusDoesNotWaitForEndOfStream() =
        withOpenBody("/v1/health", 1) { api -> assertEquals(200, api.healthStatus()) }

    private fun withOpenBody(path: String, bytes: Int, request: (Api) -> Unit) {
        ArchiveHttpFixture().use { http ->
            val release = CountDownLatch(1)
            val timedOut = CountDownLatch(1)
            http.respond(path) {
                it.sendResponseHeaders(200, 0)
                it.responseBody.write(ByteArray(bytes))
                it.responseBody.flush()
                if (!release.await(2, TimeUnit.SECONDS)) timedOut.countDown()
            }
            try {
                request(http.client)
                assertEquals(1L, timedOut.count)
            } finally {
                release.countDown()
            }
        }
    }

    @Test
    fun chunkedViewStopsAtLimitAndOverviewIsUnbounded() {
        ArchiveHttpFixture().use { http ->
            val json = "\"" + "a".repeat(200000) + "\""
            for (view in listOf("intent", "overview")) {
                http.respond(Api.VIEW_PATH) {
                    it.sendResponseHeaders(200, 0)
                    it.responseBody.write(json.toByteArray())
                }
                fun fetch() =
                    http.client.requestJson("POST", Api.VIEW_PATH, JSONObject().put("view", view))
                if (view == "intent")
                    assertEquals(
                        "Groessenlimit ueberschritten",
                        assertThrows(Exception::class.java) { fetch() }.message,
                    )
                else assertEquals(200000, (fetch() as String).length)
            }
        }
    }

    @Test
    fun serverErrorDetailsAreScopedToTheirRoutesAndByteBudget() {
        ArchiveHttpFixture().use { http ->
            val detail = """{"message":"Factory detail"}"""
            fun failure(method: String, path: String, status: Int, json: String = detail): String? {
                http.reply(path, status, json)
                val error =
                    assertThrows(Api.HttpFailure::class.java) {
                        http.client.request(method, path, null)
                    }
                assertEquals(status, error.status)
                assertEquals(method, http.requests(path).last().method)
                return error.message
            }
            assertEquals(
                "Factory HTTP 409: Factory detail",
                failure("GET", "/v1/projects/id/usage", 409),
            )
            for (path in
                listOf(
                    "/v1/commands/id/queued-prompt",
                    "/v1/commands/id/manual-prompt",
                    "/v1/projects/id/releases",
                    "/v1/projects/id/project-engineer",
                    "/v1/projects/id/release-agent",
                )) {
                assertEquals("Factory detail", failure("POST", path, 409))
                assertEquals("Factory HTTP 500", failure("POST", path, 500))
            }
            val prompt = "/v1/directs/id/prompt"
            assertEquals("Factory detail", failure("POST", prompt, 500))
            assertEquals("Factory HTTP 500", failure("GET", prompt, 500))
            assertEquals("Factory HTTP 500", failure("POST", prompt, 500, "<html>"))
            assertEquals(
                "Factory HTTP 500",
                failure("POST", prompt, 500, """{"message":"${"x".repeat(4096)}"}"""),
            )
            assertEquals(
                "Factory HTTP 401: Anmeldung widerrufen/ungueltig",
                failure("GET", "/v1/status", 401),
            )
        }
    }
}

class ApiTransportCacheTest {
    @Test
    fun completeDocumentRevalidationReparsesOriginalJsonOnlyForItsOwner() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/desktop/intents/i/context?complete=true"
            http.reply(path, json = """{"id":"original"}""", headers = mapOf("ETag" to "\"one\""))
            repeat(2) { http.reply(path, 304, "") }
            http.client.request("GET", path, null).put("id", "mutated")
            assertEquals("original", http.client.request("GET", path, null).getString("id"))
            assertEquals(
                304,
                assertThrows(Api.HttpFailure::class.java) {
                        Api(http.base, "other").request("GET", path, null)
                    }
                    .status,
            )
            assertEquals(
                listOf(null, "\"one\"", null),
                http.requests(path).map { it.headers.getFirst("If-None-Match") },
            )
        }
    }

    @Test
    fun completeDocumentReplacementWithoutTagDropsOldValidator() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/desktop/intents/i/context?complete=true"
            http.reply(path, json = """{"id":"first"}""", headers = mapOf("ETag" to "\"one\""))
            http.reply(path, json = """{"id":"second"}""")
            http.reply(path, 304, "")
            assertEquals("first", http.client.request("GET", path, null).getString("id"))
            assertEquals("second", http.client.request("GET", path, null).getString("id"))
            assertEquals(
                304,
                assertThrows(Api.HttpFailure::class.java) { http.client.request("GET", path, null) }
                    .status,
            )
            assertEquals(
                listOf(null, "\"one\"", null),
                http.requests(path).map { it.headers.getFirst("If-None-Match") },
            )
        }
    }
}
