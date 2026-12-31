package dev.yoloforge.mobile

import java.io.IOException
import java.math.BigInteger
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectUsageTest {
    @Test
    fun actualHttpFailureKeepsTheDatabaseCauseInTheUsageView() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/projects/p/usage"
            val cause =
                "Project usage database evaluation failed: invalid column type for tokens_input"
            http.reply(
                path,
                500,
                JSONObject().put("code", "internal").put("message", cause).toString(),
            )
            val result =
                ProjectUsage.read({ http.client.request("GET", it, null) }, "p", 0, LocalDate.now())
            assertEquals(
                ArchiveHttpFixture.Request("GET", "", "HTTP/1.1"),
                http.requests(path).single(),
            )
            assertNull(result.summary)
            assertTrue(
                result.error,
                requireNotNull(result.error).contains("invalid column type for tokens_input"),
            )
            assertTrue(result.error, requireNotNull(result.error).contains("HTTP 500"))
        }
    }

    private fun report(): JSONObject {
        return JSONObject()
            .put("project_id", "p")
            .put("first_observed_unix_ms", 1750000000000L)
            .put(
                "groups",
                JSONArray()
                    .put(
                        JSONObject()
                            .put("assistant_messages", 2)
                            .put("messages_missing_tokens", 1)
                            .put(
                                "tokens",
                                JSONObject()
                                    .put("input", 2400)
                                    .put("output", 600)
                                    .put("reasoning", 700)
                                    .put("cache", JSONObject().put("read", 1100).put("write", 500)),
                            )
                    ),
            )
    }

    @Test
    fun totalsAndInclusiveAverageMatchDesktop() {
        val start =
            Instant.ofEpochMilli(1750000000000L).atZone(ZoneId.systemDefault()).toLocalDate()
        val result =
            ProjectUsage.read(
                ProjectUsage.Reader { path: String? ->
                    assertEquals("/v1/projects/p/usage", path)
                    report()
                },
                "p",
                0,
                start.plusDays(2),
            )
        assertNull(result.error)
        assertTrue(requireNotNull(result.summary).recorded)
        assertEquals(BigInteger("3000"), requireNotNull(result.summary).total)
        assertEquals(BigInteger("1000"), requireNotNull(result.summary).average)
        assertEquals(start, requireNotNull(result.summary).since)
        assertTrue(requireNotNull(result.summary).text().contains("3.000"))
    }

    @Test
    fun emptyMissingAndRecordedZeroAreDistinctFromFailures() {
        var report = report().put("groups", JSONArray())
        assertFalse(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded)
        report = report()
        val group = report.getJSONArray("groups").getJSONObject(0)
        group.put("messages_missing_tokens", 2)
        assertFalse(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded)
        group.put("messages_missing_tokens", 0)
        group.getJSONObject("tokens").put("input", 0).put("output", 0)
        assertTrue(ProjectUsage.summarize(report, 0, LocalDate.now()).recorded)
        val failure =
            ProjectUsage.read(
                ProjectUsage.Reader { path: String? -> throw IOException("Connection refused") },
                "p",
                0,
                LocalDate.now(),
            )
        assertNull(failure.summary)
        assertTrue(requireNotNull(failure.error).contains("Connection refused"))
        val invalid =
            ProjectUsage.read(
                ProjectUsage.Reader { path: String? -> JSONObject().put("project_id", "p") },
                "p",
                0,
                LocalDate.now(),
            )
        assertNull(invalid.summary)
        assertTrue(requireNotNull(invalid.error).contains("groups"))
    }

    @Test
    fun unsignedTotalsAndCreationFallbackAreExact() {
        val report = report().put("first_observed_unix_ms", JSONObject.NULL)
        report
            .getJSONArray("groups")
            .getJSONObject(0)
            .getJSONObject("tokens")
            .put("input", BigInteger("18446744073709551615"))
            .put("output", 1)
        val summary = ProjectUsage.summarize(report, 1750000000000L, LocalDate.now())
        assertEquals(BigInteger("18446744073709551616"), summary.total)
        assertTrue(summary.projectCreation)
        assertNotNull(summary.since)
    }
}
