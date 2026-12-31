package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiRetiredInterfacesTest {
    @Test
    fun missingCurrentSettingsRouteIsAnHttpFailureNotACompatibilitySuccess() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/tasks/00000000-0000-0000-0000-000000000001/settings"
            for (message in listOf("Route not found", "Requested aggregate not found")) {
                http.reply(
                    path,
                    404,
                    JSONObject().put("code", "not_found").put("message", message).toString(),
                )
                val failure =
                    assertThrows(Api.HttpFailure::class.java) {
                        http.client.request("GET", path, null)
                    }
                assertEquals(404, failure.status)
            }
            assertEquals(2, http.count(path))
            http.reply(
                path,
                json = """{"include_project_knowledge":true,"grill_me":false,"local_mcps":[]}""",
            )
            val current = http.client.request("GET", path, null)
            assertTrue(current.getBoolean("include_project_knowledge"))
            assertFalse(current.getBoolean("grill_me"))
            assertEquals(3, http.count(path))
        }
    }

    @Test
    fun presenceProjectionNeverQueriesAnOlderInfrastructureEndpoint() {
        val snapshot = JSONObject().put("commands", org.json.JSONArray())
        val presence =
            JSONObject()
                .put("runners", org.json.JSONArray())
                .put("runner_work", JSONObject())
                .put("runner_activity", JSONObject())
        val projected = Infrastructure.observePresence(snapshot, presence, null)!!
        assertEquals(0, projected.getJSONArray("runners").length())
        assertEquals(0, projected.getJSONObject("runner_work").length())
        assertFalse(projected.has("_legacy_runner_work"))
        assertFalse(projected.has("_legacy_runner_error"))
    }
}
