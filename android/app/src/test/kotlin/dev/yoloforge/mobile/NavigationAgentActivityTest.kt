package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class NavigationAgentActivityTest {
    @Test
    fun integratorOnlyWorksForActiveFactorySessionsInTheCurrentOnlineProject() {
        for (state in
            listOf("accepted", "finalizing", "waiting_input", "pending", "failed", "completed")) {
            val sessions = listOf(JSONObject().put("role", "merger").put("state", state))
            assertEquals(
                state,
                state in listOf("accepted", "finalizing"),
                navigationAgentWorking(true, true, "merger", sessions),
            )
            assertFalse(navigationAgentWorking(false, true, "merger", sessions))
            assertFalse(navigationAgentWorking(true, false, "merger", sessions))
            assertFalse(navigationAgentWorking(true, true, "engineer", sessions))
        }
        assertFalse(navigationAgentWorking(true, true, "merger", emptyList()))
    }
}
