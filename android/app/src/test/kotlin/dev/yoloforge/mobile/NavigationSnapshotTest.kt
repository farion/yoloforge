package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class NavigationSnapshotTest {
    @Test
    fun cliPreviewTogglesAreIndependentAndOldStateDefaultsToVisible() {
        val old = NavigationSnapshot.fromLegacyJson(JSONObject("""{"overviewPreview":false}"""))
        assertFalse(old.overviewPreview)
        assertTrue(old.intentPreview)
        assertTrue(old.chatPreview)
        for (overview in listOf(false, true)) for (intent in listOf(false, true)) for (chat in
            listOf(false, true)) {
            val state =
                NavigationSnapshot(
                    overviewPreview = overview,
                    intentPreview = intent,
                    chatPreview = chat,
                )
            assertEquals(state, NavigationSnapshot.fromLegacyJson(state.toLegacyJson()))
        }
    }

    @Test
    fun activeIntentPaneAndIntegratorSelectionSurviveProcessRoundtrip() {
        for (pane in IntentPane.entries) {
            val saved =
                NavigationSnapshot(
                    project = "project",
                    destination = NavigationDestination.Execution("run", "intent"),
                    restoreConversation = true,
                    sessionPane = pane,
                    sessionIntegrator = true,
                )
            assertEquals(saved, NavigationSnapshot.fromLegacyJson(saved.toLegacyJson()))
        }
        assertEquals(IntentPane.SESSION, IntentPane.restore("removed-by-update"))
    }

    @Test
    fun processRoundtripPreservesEveryDestinationAndItsContext() {
        val destinations =
            listOf(
                NavigationDestination.Home,
                NavigationDestination.Connection,
                NavigationDestination.AppSettings,
                NavigationDestination.NotificationSettings,
                NavigationDestination.LanguageSettings,
                NavigationDestination.Editor(null),
                NavigationDestination.Editor("draft"),
                NavigationDestination.Archive("command", 42, 3),
                NavigationDestination.Chat("chat"),
                NavigationDestination.Release("release"),
                NavigationDestination.Execution("command", "intent"),
                NavigationDestination.Intent("intent"),
            )
        for (destination in destinations) {
            val state =
                NavigationSnapshot(
                    section = Section.SESSIONS,
                    endpoint = "https://factory.example",
                    project = "project",
                    destination = destination,
                    sessionArchive = true,
                    overviewPreview = false,
                    overviewSession = true,
                    overviewStage = 3,
                    overviewScroll = listOf(10, 20, 30, 40),
                    overviewExpanded = listOf(true, false, true, false),
                    queryJson = """{"view":"sessions","closed":true}""",
                )
            assertEquals(
                state,
                NavigationSnapshot.fromLegacyJson(JSONObject(state.toLegacyJson().toString())),
            )
        }
    }

    @Test
    fun retiredAndUnknownSectionsRemainRestorableAcrossAppUpdates() {
        assertEquals(Section.LOG, Section.restore("DIAGNOSE"))
        for (name in listOf("INBOX", "NOTIFICATIONS", "removed-by-update", "")) {
            assertEquals(Section.OVERVIEW, Section.restore(name))
        }
    }

    @Test
    fun malformedOrOldStateCannotCrashRestorationOrAddressAnInvalidOverviewLane() {
        val state =
            NavigationSnapshot.fromLegacyJson(
                JSONObject()
                    .put("overviewStage", 10)
                    .put("viewQuery", "{")
                    .put("overviewScrollY", JSONArray().put(-20))
                    .put("overviewExpanded", JSONArray().put(true))
            )
        assertEquals(3, state.overviewStage)
        assertEquals("{}", state.queryJson)
        assertEquals(listOf(0, 0, 0, 0), state.overviewScroll)
        assertEquals(listOf(false, false, false, false), state.overviewExpanded)
        assertTrue(state.overviewPreview)
    }

    @Test
    fun oldOverlappingFlagsNormalizeToOneDestinationWithExistingRestorePriority() {
        val old =
            JSONObject()
                .put("connectionDetails", true)
                .put("compose", true)
                .put("openRun", "execution")
                .put("openTicket", "intent")
                .put("openDirect", "chat")
        val state = NavigationSnapshot.fromLegacyJson(old)
        assertEquals(NavigationDestination.Connection, state.destination)
        val normalized = state.toLegacyJson()
        assertTrue(normalized.optBoolean("connectionDetails"))
        for (key in listOf("compose", "openRun", "openTicket", "openDirect")) assertFalse(
            normalized.has(key)
        )
    }
}
