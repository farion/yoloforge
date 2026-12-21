package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class RemainingMigrationCompatibilityTest {
    @Test fun optionalNavigationAndUnselectedRunnerRemainValidInputs() {
        val flow = IntentFlow(JSONObject().put("server_capabilities",
            org.json.JSONArray().put("indexed-desktop-reads-v1")))
        assertEquals(0, flow.intentMenuDraftCount(null, false, null))
        assertEquals(0, flow.directsMenuCount("demo", true, null))
        assertNull(Infrastructure.observePresence(Api("http://127.0.0.1:1", "unused"), JSONObject(), null, null))
        assertThrows(IntentFlow.IncompatibleServer::class.java) { IntentFlow.validate(null) }
        assertThrows(IntentFlow.IncompatibleServer::class.java) { flow.currentRun(null) }
    }

    @Test fun nonBreakingSpacesKeepJavaBlanknessInDiagnosticAndResourceLabels() {
        assertEquals("\u00a0", IntentFlow.directStartupLabel("\u00a0"))
        assertNull(IntentFlow.directStartupLabel(" \t\n"))
        assertEquals("\u00a0 · Ping unbekannt", Infrastructure.address(JSONObject().put("ip", "\u00a0"), false))
        assertEquals("IP unbekannt · Ping unbekannt", Infrastructure.address(JSONObject().put("ip", "\t"), false))
        assertEquals("v\u00a0", Infrastructure.version("\u00a0", -1))
    }

    @Test fun publicProjectionApisKeepTheirStaticJavaEntryPoints() {
        for ((type, name) in listOf(
            FactoryStyle::class.java to "dp",
            Infrastructure::class.java to "readClients",
            ProjectAutomation::class.java to "timeline",
            IntentFlow::class.java to "field",
            IntentState::class.java to "parse",
            OverviewMotion::class.java to "changedLanes",
        )) {
            assertTrue("$type/$name", type.declaredMethods.filter { it.name == name }.all {
                java.lang.reflect.Modifier.isStatic(it.modifiers)
            })
            assertTrue("$type/$name", type.declaredMethods.any { it.name == name })
        }
    }
}
