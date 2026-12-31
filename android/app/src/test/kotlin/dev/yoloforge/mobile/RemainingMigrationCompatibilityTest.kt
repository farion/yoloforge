package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RemainingMigrationCompatibilityTest {
    @Test
    fun optionalNavigationAndUnselectedRunnerRemainValidInputs() {
        val flow =
            IntentFlow(
                JSONObject()
                    .put(
                        "server_capabilities",
                        org.json.JSONArray().put("indexed-desktop-reads-v1"),
                    )
            )
        assertEquals(0, flow.intentMenuDraftCount(null, false, null))
        assertEquals(0, flow.directsMenuCount("demo", true, null))
        assertNull(Infrastructure.observePresence(JSONObject(), null, null))
        assertThrows(IntentFlow.IncompatibleServer::class.java) { IntentFlow.validate(null) }
        assertThrows(IntentFlow.IncompatibleServer::class.java) { flow.currentRun(null) }
    }

    @Test
    fun nonBreakingSpacesKeepJavaBlanknessInDiagnosticAndResourceLabels() {
        assertEquals("\u00a0", IntentFlow.directStartupLabel("\u00a0"))
        assertNull(IntentFlow.directStartupLabel(" \t\n"))
        assertEquals(
            "\u00a0 · Ping unbekannt",
            Infrastructure.address(JSONObject().put("ip", "\u00a0"), false),
        )
        assertEquals(
            "IP unbekannt · Ping unbekannt",
            Infrastructure.address(JSONObject().put("ip", "\t"), false),
        )
        assertEquals("v\u00a0", Infrastructure.version("\u00a0", -1))
    }

    @Test
    fun changesMarkBothEndsOfMovesAndTheSourceOfRemovedCards() {
        val previous = mutableMapOf("moving" to 0, "removed" to 1, "stable" to 2)
        val next = mutableMapOf("moving" to 3, "stable" to 2)
        assertArrayEquals(
            booleanArrayOf(true, true, false, true),
            OverviewMotion.changedLanes(previous, next, 4),
        )
    }

    @Test
    fun missingAndExplicitlyNullFieldsDoNotLeakJsonNullIntoLabels() {
        val row = JSONObject().put("name", JSONObject.NULL)
        assertEquals("", IntentFlow.field(row, "missing"))
        assertEquals("", IntentFlow.field(row, "name"))
        assertEquals("null", IntentFlow.field(row.put("name", "null"), "name"))
    }
}
