package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectEngineerTest {
    @Test
    fun openingKeepsTheDeliveryKeyLocalAndDoesNotSendAPrompt() {
        val pending = JSONObject().put("request_id", "local-delivery-key")
        for (route in arrayOf<String>("project-engineer", "release-agent")) {
            val path = "/v1/projects/project/" + route
            assertTrue(ProjectEngineer.openRequest("POST", path))
            assertNull(Outbox.requestBody("POST", path, pending))
            assertSame(pending, Outbox.requestBody("PATCH", path, pending))
        }
        assertEquals("local-delivery-key", pending.getString("request_id"))
        for (path in
            arrayOf<String>(
                "/v1/projects/project/releases",
                "/v1/directs/direct/prompt",
                "/v1/runners/runner/project-engineer/project",
            )) {
            assertFalse(ProjectEngineer.openRequest("POST", path))
            assertSame(pending, Outbox.requestBody("POST", path, pending))
        }
    }

    @Test
    fun allEngineerLinksUseProjectIdentityNotAnAgentSession() {
        assertTrue(ProjectEngineer.isEngineer("engineer"))
        for (role in arrayOf<String?>("merger", "orchestrator", "direct", "", null)) assertFalse(
            ProjectEngineer.isEngineer(role)
        )
    }

    @Test
    fun missingSnapshotRequiresTheCanonicalEndpointNotAReadOnlySession() {
        assertNull(ProjectEngineer.direct(null, "project"))
        assertNull(ProjectEngineer.direct(JSONArray(), "project"))
    }

    @Test
    fun reopeningSelectsTheSameDirectWithOrWithoutANativeRoot() {
        val engineer =
            JSONObject()
                .put("id", "engineer")
                .put("project_id", "project")
                .put("release_agent", true)
        val snapshot =
            JSONArray()
                .put(JSONObject().put("id", "chat").put("project_id", "project"))
                .put(
                    JSONObject()
                        .put("id", "other")
                        .put("project_id", "other")
                        .put("release_agent", true)
                )
                .put(engineer)
        assertSame(engineer, ProjectEngineer.direct(snapshot, "project"))
        engineer.put("root_command_id", "native")
        assertSame(engineer, ProjectEngineer.direct(snapshot, "project"))
        engineer.remove("root_command_id")
        assertSame(engineer, ProjectEngineer.direct(snapshot, "project"))
    }
}
