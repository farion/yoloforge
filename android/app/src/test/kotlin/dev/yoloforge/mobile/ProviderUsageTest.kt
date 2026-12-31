package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProviderUsageTest {
    @Test
    fun failedRefreshKeepsPreviousRowsAndSuccessfulEmptyResponseRemovesThem() {
        val previous =
            JSONArray(
                """[{"access_id":"account","provider_id":"openai","name":"Work",
            "checked_unix_ms":100,"windows":[{"duration_seconds":60,"remaining_percent":42,
            "resets_unix_ms":1000}]}]"""
            )
        val failed = ProviderUsage.read { throw IOException("HTTP 503") }
        assertSame(previous, failed.rowsOr(previous))
        assertNotNull(failed.error)
        val row = previous.getJSONObject(0)
        assertEquals(42.0, ProviderUsage.remaining(row, 200, true))
        row.put("issue", "request_failed")
        assertEquals(42.0, ProviderUsage.remaining(row, 200, true))
        assertEquals(100L, row.getLong("checked_unix_ms"))
        assertNull(ProviderUsage.remaining(row, 1000, true))
        row.put("issue", "authentication_required")
        assertNull(ProviderUsage.remaining(row, 200, true))
        assertEquals(0, ProviderUsage.read { JSONArray() }.rowsOr(previous).length())
    }

    @Test
    fun quotaObservationsReadTheFactoryCacheNotAnExternalProvider() {
        val paths = mutableListOf<String>()
        val read =
            ProviderUsage.read { path ->
                paths.add(path)
                JSONArray()
            }
        assertEquals(listOf("/v1/models/usage"), paths)
        assertNull(read.error)
        assertEquals(0, read.rows!!.length())
    }

    @Test
    fun quotaColorUsesPercentagePointDeficitLikeDesktop() {
        val cases =
            arrayOf<DoubleArray>(
                doubleArrayOf(50.01, 0.5),
                doubleArrayOf(50.0, 0.5),
                doubleArrayOf(49.99, 0.5),
                doubleArrayOf(30.0, 0.5),
                doubleArrayOf(10.0, 0.5),
                doubleArrayOf(9.99, 0.5),
                doubleArrayOf(60.0, 1.0),
                doubleArrayOf(59.99, 1.0),
                doubleArrayOf(5.0, 0.04),
                doubleArrayOf(0.0, 0.2),
            )
        val colors =
            intArrayOf(
                FactoryStyle.GREEN,
                FactoryStyle.GREEN,
                ProviderUsage.ORANGE,
                ProviderUsage.ORANGE,
                ProviderUsage.ORANGE,
                FactoryStyle.RED,
                ProviderUsage.ORANGE,
                FactoryStyle.RED,
                FactoryStyle.GREEN,
                ProviderUsage.ORANGE,
            )
        for (i in cases.indices) {
            assertEquals(
                colors[i].toLong(),
                requireNotNull(ProviderUsage).barColor(cases[i][0], cases[i][1]).toLong(),
            )
        }
        assertEquals(FactoryStyle.MUTED.toLong(), ProviderUsage.barColor(null, 0.5).toLong())
        assertEquals(FactoryStyle.RED.toLong(), ProviderUsage.barColor(0.0, null).toLong())
        assertEquals(FactoryStyle.RED.toLong(), ProviderUsage.barColor(5.0, null).toLong())
        assertEquals(FactoryStyle.AMBER.toLong(), ProviderUsage.barColor(20.0, null).toLong())
        assertEquals(FactoryStyle.GREEN.toLong(), ProviderUsage.barColor(20.01, null).toLong())
    }

    private fun usage(access: String?, provider: String?, name: String?): JSONObject {
        return JSONObject().put("access_id", access).put("provider_id", provider).put("name", name)
    }

    @Test
    fun providerNamesMatchDesktopIncludingFallbackAndLegacyAliases() {
        val uuid = "12345678-1234-1234-1234-123456789abc"
        val cases =
            arrayOf<Array<String?>?>(
                arrayOf<String?>("claude-agent", "Claude Agent (OpenCode)"),
                arrayOf<String?>("opencode", "OpenCode (kostenlos)"),
                arrayOf<String?>("factory-github-copilot-" + uuid, "GitHub Copilot"),
                arrayOf<String?>("factory-google-" + uuid, "Google Gemini"),
                arrayOf<String?>("factory-openrouter-" + uuid, "OpenRouter"),
                arrayOf<String?>("factory-anthropic-" + uuid, "Anthropic (Claude)"),
                arrayOf<String?>("factory-litellm-" + uuid, "LiteLLM"),
                arrayOf<String?>("factory-ollama-" + uuid, "Ollama"),
                arrayOf<String?>("factory-opencode-console-" + uuid, "OpenCode Console"),
                arrayOf<String?>("factory-openai-" + uuid, "OpenAI (ChatGPT)"),
            )
        for (entry in cases) {
            val row = usage(requireNotNull(entry)[0], requireNotNull(entry)[0], "Work")
            assertEquals(requireNotNull(entry)[1], ProviderUsage.providerLabel(row))
            assertEquals("Work  " + requireNotNull(entry)[1], ProviderUsage.rowLabel(row))
            assertTrue(
                requireNotNull(ProviderUsage.details(row, true, 100))
                    .startsWith("Work\n" + entry[1] + "\n")
            )
        }
        assertEquals(
            "Work  OpenAI (ChatGPT)",
            ProviderUsage.rowLabel(usage("legacy", "openai", "Work")),
        )
        // The reserved access wins over a misleading integration id.
        assertEquals(
            "Google Gemini",
            ProviderUsage.providerLabel(usage("factory-google-" + uuid, "openai", "Work")),
        )
        assertEquals(
            "Claude  Claude Agent (OpenCode)",
            ProviderUsage.rowLabel(usage("claude-agent", "", "Claude")),
        )
        assertEquals(
            "AI  Google Gemini",
            ProviderUsage.rowLabel(usage("factory-google-" + uuid, "", "AI")),
        )
        for (name in
            arrayOf<String>("OpenAI (ChatGPT)", "OpenAI", " OpenAI ", "My OpenAI (ChatGPT)")) {
            assertEquals(name, ProviderUsage.rowLabel(usage("legacy", "openai", name)))
        }
        assertEquals(
            "claude agent",
            ProviderUsage.rowLabel(usage("claude-agent", "", "claude agent")),
        )
        val custom = usage("custom", "custom", "Mine")
        assertEquals("Mine", ProviderUsage.rowLabel(custom))
        assertTrue(ProviderUsage.details(custom, false, 100).startsWith("Mine\ncustom\n"))
        assertNull(ProviderUsage.providerLabel(usage("factory-google-invalid", "", "Mine")))
        assertNull(ProviderUsage.providerLabel(usage("factory-github-copilot-invalid", "", "Mine")))
    }

    @Test
    fun remainingTimeDecreasesUsingBindingWindow() {
        val duration = 604800L
        val reset = duration * 1000 + 100
        val binding = window(40.0, reset, null).put("duration_seconds", duration)
        val row =
            JSONObject()
                .put(
                    "windows",
                    JSONArray()
                        .put(window(0.0, reset, "model"))
                        .put(window(90.0, reset, null))
                        .put(binding),
                )
        assertEquals(
            1.0,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 0, true)),
            0.000001,
        )
        assertEquals(
            1.0,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 100, true)),
            0.000001,
        )
        assertEquals(
            0.75,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 100 + duration * 250, true)),
            0.000001,
        )
        assertEquals(
            0.5,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 100 + duration * 500, true)),
            0.000001,
        )
        assertEquals(
            0.25,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 100 + duration * 750, true)),
            0.000001,
        )
        assertTrue(
            requireNotNull(ProviderUsage.remainingTimeFraction(row, reset - 1, true)) < 0.001
        )
        assertNull(ProviderUsage.remainingTimeFraction(row, reset, true))
        assertNull(ProviderUsage.remainingTimeFraction(row, 100, false))
        binding.put("duration_seconds", 0)
        assertNull(ProviderUsage.remainingTimeFraction(row, 100, true))
        binding.put("duration_seconds", duration).put("resets_unix_ms", JSONObject.NULL)
        assertNull(ProviderUsage.remainingTimeFraction(row, 100, true))
        binding.put("resets_unix_ms", reset)
        row.put("issue", "request_failed")
        assertEquals(
            1.0,
            requireNotNull(ProviderUsage.remainingTimeFraction(row, 100, true)),
            0.000001,
        )
    }

    @Test
    fun quotaReadsNeverFallBackToPerProviderStatusQueries() {
        for (missing in booleanArrayOf(false, true)) {
            val paths = mutableListOf<String?>()
            val result =
                ProviderUsage.read(
                    ProviderUsage.Reader { path: String? ->
                        paths.add(path)
                        if (path == "/v1/models/usage") {
                            if (missing) throw Api.HttpFailure(404)
                            return@Reader JSONArray()
                        }
                        fail("Unexpected additional request: $path")
                        JSONArray()
                    }
                )
            assertEquals(listOf("/v1/models/usage"), paths)
            if (missing) {
                assertNull(result.rows)
                assertNotNull(result.error)
            } else {
                assertEquals(0, requireNotNull(result.rows).length())
                assertNull(result.error)
            }
        }
    }

    @Test
    fun failedProviderDiscoveryIsNotAnEmptyActiveList() {
        val result =
            ProviderUsage.read(
                ProviderUsage.Reader { path: String? -> throw IOException("offline") }
            )
        assertNull(result.rows)
        assertNotNull(result.error)
        val empty =
            ProviderUsage.read(
                ProviderUsage.Reader { path: String? ->
                    if (path == "/v1/models/usage") JSONArray()
                    else JSONObject().put("accesses", JSONArray())
                }
            )
        assertNotNull(empty.rows)
        assertEquals(0, requireNotNull(empty.rows).length().toLong())
        assertNull(empty.error)
    }

    @Test
    fun currentQuotaRowsRemainUnchanged() {
        val rows =
            JSONArray()
                .put(
                    JSONObject()
                        .put("access_id", "factory-test")
                        .put("name", "Work")
                        .put("issue", JSONObject.NULL)
                )
        val result =
            ProviderUsage.read(
                ProviderUsage.Reader { path: String? ->
                    assertEquals("/v1/models/usage", path)
                    rows
                }
            )
        assertSame(rows, result.rows)
        assertNull(result.error)
        assertEquals(1, requireNotNull(result.rows).length().toLong())
        assertEquals("Work", requireNotNull(result.rows).getJSONObject(0).getString("name"))
        assertTrue(requireNotNull(result.rows).getJSONObject(0).isNull("issue"))
    }

    @Test
    fun googleCloudModelQuotaAndSetupStatusMatchDesktop() {
        val row =
            requireNotNull(
                JSONObject()
                    .put("name", "Gemini")
                    .put("provider_id", "google")
                    .put("issue", JSONObject.NULL)
                    .put(
                        "windows",
                        JSONArray()
                            .put(window(70.0, null, "flash requests").put("duration_seconds", 60))
                            .put(window(0.0, null, "pro requests").put("duration_seconds", 86400)),
                    )
            )
        assertEquals(0.0, requireNotNull(ProviderUsage.remaining(row, 100, true)), 0.001)
        assertNull(ProviderUsage.remainingTimeFraction(row, 100, true))
        assertTrue(ProviderUsage.details(row, true, 100).contains("verzögert"))
        assertTrue(ProviderUsage.details(row, true, 100).contains("Minuten"))
        row.put("issue", "cloud_configuration_required")
        assertNull(ProviderUsage.remaining(row, 100, true))
        assertTrue(ProviderUsage.details(row, true, 100).contains("Factory-Settings"))
        row.put("issue", "cloud_metrics_unavailable")
        assertTrue(ProviderUsage.details(row, true, 100).contains("keine passenden"))
        row.put("issue", "authentication_required")
        assertTrue(ProviderUsage.details(row, true, 100).contains("Monitoring Viewer"))
        for (issue in
            arrayOf<Array<String?>>(
                arrayOf<String?>("cloud_permission_denied", "HTTP 403"),
                arrayOf<String?>("cloud_resource_not_found", "HTTP 404"),
                arrayOf<String?>("cloud_invalid_request", "HTTP 400"),
                arrayOf<String?>("cloud_api_disabled", "nicht aktiviert"),
                arrayOf<String?>("cloud_billing_required", "kostenpflichtig"),
            )) {
            row.put("issue", issue[0])
            assertNull(ProviderUsage.remaining(row, 100, true))
            assertTrue(
                requireNotNull(ProviderUsage.details(row, true, 100))
                    .contains(requireNotNull(issue[1]))
            )
        }
        row.put("issue", JSONObject.NULL).put("provider_id", "openai")
        assertNull(ProviderUsage.remaining(row, 100, true))
    }

    private fun window(percent: Double?, reset: Long?, scope: String?): JSONObject {
        return JSONObject()
            .put("remaining_percent", if (percent == null) JSONObject.NULL else percent)
            .put("duration_seconds", 18000)
            .put("scope", if (scope == null) JSONObject.NULL else scope)
            .put("resets_unix_ms", if (reset == null) JSONObject.NULL else reset)
    }

    @Test
    fun limitsMatchDesktopAndDoNotConfuseMissingWithZero() {
        val row =
            JSONObject()
                .put("name", "ChatGPT")
                .put("provider_id", "openai")
                .put("plan", "pro")
                .put("issue", JSONObject.NULL)
                .put("checked_unix_ms", 100)
                .put(
                    "windows",
                    JSONArray()
                        .put(window(65.0, 200L, null))
                        .put(window(32.0, 300L, null))
                        .put(window(0.0, 400L, "Special model")),
                )
        assertEquals(32.0, requireNotNull(ProviderUsage.remaining(row, 100, true)), 0.001)
        assertNull(ProviderUsage.remaining(row, 100, false))
        assertNull(ProviderUsage.remaining(row, 200, true))
        row.put("windows", JSONArray().put(window(0.0, 300L, null)))
        assertEquals(0.0, requireNotNull(ProviderUsage.remaining(row, 100, true)), 0.001)
        row.put("issue", "request_failed")
        assertEquals(0.0, requireNotNull(ProviderUsage.remaining(row, 100, true)), 0.001)
        assertTrue(ProviderUsage.details(row, true, 100).contains("automatisch"))
        row.put("issue", "not_reported")
        assertTrue(ProviderUsage.details(row, true, 100).contains("kein Restkontingent"))
        row.put("issue", JSONObject.NULL).put("windows", JSONArray().put(window(null, null, null)))
        assertNull(ProviderUsage.remaining(row, 100, true))
    }

    @Test
    fun resetCountdownMatchesDesktopAndBindingPercentage() {
        val now = 100L
        val binding = window(32.0, null, null)
        val row =
            JSONObject()
                .put(
                    "windows",
                    JSONArray()
                        .put(window(65.0, 200L, null))
                        .put(binding)
                        .put(window(0.0, 300L, "model")),
                )
        assertNull(ProviderUsage.resetCountdown(row, now, true))
        val minutes = longArrayOf(7740, 1440, 1439, 60, 59, 0)
        val labels = arrayOf<String?>("5d 9h", "1d 0h", "23h 59m", "1h 0m", "59m", "<1m")
        for (i in minutes.indices) {
            binding.put("resets_unix_ms", now + minutes[i] * 60000 + 1)
            assertEquals(labels[i], ProviderUsage.resetCountdown(row, now, true))
            assertNull(ProviderUsage.resetCountdown(row, now, false))
        }
        binding.put("resets_unix_ms", now)
        assertNull(ProviderUsage.resetCountdown(row, now, true))
        binding.put("resets_unix_ms", 1000).put("remaining_percent", 0)
        row.put("issue", "request_failed")
        assertEquals("<1m", ProviderUsage.resetCountdown(row, now, true))
    }
}
