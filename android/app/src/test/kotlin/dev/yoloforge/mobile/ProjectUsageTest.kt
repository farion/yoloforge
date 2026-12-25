package dev.yoloforge.mobile

import java.io.BufferedReader
import java.io.IOException
import java.io.InputStreamReader
import java.math.BigInteger
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.concurrent.Callable
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ProjectUsageTest {
    @Test
    fun actualHttpFailureKeepsTheDatabaseCauseInTheUsageView() {
        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { server ->
            server.setSoTimeout(3000)
            val response = FutureTask<Void>(Callable {
                server.accept().use { socket ->
                    socket.setSoTimeout(3000)
                    val request = BufferedReader(
                        InputStreamReader(
                            socket.getInputStream(), StandardCharsets.UTF_8
                        )
                    )
                    assertEquals("GET /v1/projects/p/usage HTTP/1.1", request.readLine())
                    while (!request.readLine().isEmpty()) {
                    }
                    val body = JSONObject().put("code", "internal")
                        .put(
                            "message",
                            "Project usage database evaluation failed: invalid column type for tokens_input"
                        )
                        .toString().toByteArray(StandardCharsets.UTF_8)
                    socket.getOutputStream().write(
                        (("HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\n"
                                + "Content-Length: " + body.size + "\r\nConnection: close\r\n\r\n")).toByteArray(
                            StandardCharsets.UTF_8
                        )
                    )
                    socket.getOutputStream().write(body)

                }
                null
            })
            val responder = Thread(response)
            responder.start()
            val api = Api("http://127.0.0.1:" + server.getLocalPort(), null)
            val result = ProjectUsage.read(ProjectUsage.Reader { path: String? ->
                api.request(
                    "GET",
                    requireNotNull(path),
                    null
                )
            }, "p", 0, LocalDate.now())
            response.get(4, TimeUnit.SECONDS)
            assertNull(result.summary())
            assertTrue(
                result.error(),
                requireNotNull(result.error()).contains("invalid column type for tokens_input")
            )
            assertTrue(result.error(), requireNotNull(result.error()).contains("HTTP 500"))

        }
    }

    private fun report(): JSONObject {
        return JSONObject().put("project_id", "p").put("first_observed_unix_ms", 1750000000000L)
            .put(
                "groups", JSONArray().put(
                    JSONObject().put("assistant_messages", 2)
                        .put("messages_missing_tokens", 1).put(
                            "tokens", JSONObject()
                                .put("input", 2400).put("output", 600).put("reasoning", 700)
                                .put("cache", JSONObject().put("read", 1100).put("write", 500))
                        )
                )
            )
    }

    @Test
    fun totalsAndInclusiveAverageMatchDesktop() {
        val start =
            Instant.ofEpochMilli(1750000000000L).atZone(ZoneId.systemDefault()).toLocalDate()
        val result = ProjectUsage.read(ProjectUsage.Reader { path: String? ->
            assertEquals("/v1/projects/p/usage", path)
            report()
        }, "p", 0, start.plusDays(2))
        assertNull(result.error())
        assertTrue(requireNotNull(result.summary()).recorded())
        assertEquals(BigInteger("3000"), requireNotNull(result.summary()).total())
        assertEquals(BigInteger("1000"), requireNotNull(result.summary()).average())
        assertEquals(start, requireNotNull(result.summary()).since())
        assertTrue(requireNotNull(result.summary()).text().contains("3.000"))
    }

    @Test
    fun emptyMissingAndRecordedZeroAreDistinctFromFailures() {
        var report = report().put("groups", JSONArray())
        assertFalse(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded())
        report = report()
        val group = report.getJSONArray("groups").getJSONObject(0)
        group.put("messages_missing_tokens", 2)
        assertFalse(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded())
        group.put("messages_missing_tokens", 0)
        group.getJSONObject("tokens").put("input", 0).put("output", 0)
        assertTrue(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded())
        val failure = ProjectUsage.read(
            ProjectUsage.Reader { path: String? -> throw IOException("Connection refused") },
            "p", 0, LocalDate.now()
        )
        assertNull(failure.summary())
        assertTrue(requireNotNull(failure.error()).contains("Connection refused"))
        val invalid = ProjectUsage.read(
            ProjectUsage.Reader { path: String? -> JSONObject().put("project_id", "p") },
            "p", 0, LocalDate.now()
        )
        assertNull(invalid.summary())
        assertTrue(requireNotNull(invalid.error()).contains("groups"))
    }

    @Test
    fun unsignedTotalsAndCreationFallbackAreExact() {
        val report = report().put("first_observed_unix_ms", JSONObject.NULL)
        report.getJSONArray("groups").getJSONObject(0).getJSONObject("tokens")
            .put("input", BigInteger("18446744073709551615")).put("output", 1)
        val summary = ProjectUsage.summarize(report, 1750000000000L, LocalDate.now())
        assertEquals(BigInteger("18446744073709551616"), summary.total())
        assertTrue(summary.projectCreation())
        assertNotNull(summary.since())
    }
}

