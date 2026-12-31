package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentHistoryDetailsTest {
    private fun payload(revision: Long) =
        JSONObject().put("revision", revision).put("prompt", "Original prompt")

    @Test
    fun failedSettingsDoNotDiscardTheOriginalOrderAndCanBeRetried() {
        var fail = true
        var calls = 0
        val settings = {
            calls++
            if (fail) error("settings fixture unavailable")
            payload(4)
        }
        val first =
            IntentHistoryDetails().refresh(4, false, { payload(4) }, settings, { JSONArray() })
        assertEquals("Original prompt", first.payload!!.getString("prompt"))
        assertEquals("settings fixture unavailable", first.errors["settings"])
        val passive =
            first.refresh(
                4,
                false,
                { error("cached prompt must be reused") },
                settings,
                { JSONArray() },
            )
        assertEquals(1, calls)
        fail = false
        val retried = passive.refresh(4, true, { payload(4) }, settings, { JSONArray() })
        assertTrue(retried.errors.isEmpty())
        assertEquals(4L, retried.settings!!.getLong("revision"))
        assertEquals(2, calls)
    }

    @Test
    fun settingsAndOriginalOrderRefreshWhenTheIntentRevisionChanges() {
        val prior = IntentHistoryDetails(payload(1), payload(1))
        val updated =
            prior.refresh(
                2,
                false,
                { payload(2) },
                { payload(2) },
                { error("no MCP lookup needed") },
            )
        assertEquals(2L, updated.payload!!.getLong("revision"))
        assertEquals(2L, updated.settings!!.getLong("revision"))
        updated
            .refresh(
                2,
                false,
                { error("no unchanged payload request") },
                { error("no unchanged settings request") },
                { error("no unused MCP request") },
            )
            .also { assertTrue(it.errors.isEmpty()) }
    }

    @Test
    fun unavailableSettingsDoNotBlockHistoryOrCreateAPollingLoop() {
        val first =
            IntentHistoryDetails().refresh(1, false, { payload(1) }, { null }, { JSONArray() })
        assertTrue(first.settingsUnavailable)
        assertNotNull(first.payload)
        assertTrue(first.errors.isEmpty())
        val next =
            first.refresh(
                2,
                false,
                { payload(2) },
                { error("no unsupported settings poll") },
                { JSONArray() },
            )
        assertTrue(next.errors.isEmpty())
    }

    @Test
    fun failedMcpNamesDoNotDiscardSettingsOrPreventReadingTheIntent() {
        val settings = payload(1).put("local_mcps", JSONArray().put("server"))
        val loaded =
            IntentHistoryDetails()
                .refresh(1, false, { payload(1) }, { settings }, { error("MCP names offline") })
        assertNotNull(loaded.settings)
        assertNotNull(loaded.payload)
        assertEquals("MCP names offline", loaded.errors["mcps"])
    }

    @Test(expected = InterruptedException::class)
    fun cancellationIsNotConvertedIntoAnIntentError() {
        IntentHistoryDetails()
            .refresh(1, false, { throw InterruptedException() }, { null }, { JSONArray() })
    }
}
