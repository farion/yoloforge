package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class DirectOptionsTest {
    @Test
    fun defaultModelIsRecognizableAndStillUsesServerDefault() {
        val options = DirectOptions()
        assertEquals("Default Modell", options.models.get(0).label)
        assertNull(options.models.get(0).value)
        assertTrue(options.selection("runner", 0, mutableListOf<String>()).isNull("model"))
    }

    @Test
    fun intentMcpsDisplayCatalogNamesInSavedOrderWithoutChangingIds() {
        val selected = JSONArray("[\"mcp-remote-id\",\"local-id\",\"deleted-id\"]")
        val choices =
            JSONArray(
                "[{\"id\":\"local-id\",\"name\":\"Local docs\"}," +
                    "{\"id\":\"mcp-remote-id\",\"name\":\"OpenArt\",\"remote\":true}]"
            )
        assertEquals(
            mutableListOf<String>("OpenArt", "Local docs", "deleted-id"),
            DirectOptions.mcpNames(selected, choices),
        )
        assertEquals("[\"mcp-remote-id\",\"local-id\",\"deleted-id\"]", selected.toString())
        assertTrue(DirectOptions.mcpNames(JSONArray(), choices).isEmpty())
        assertEquals(
            mutableListOf<String>("mcp-remote-id", "local-id", "deleted-id"),
            DirectOptions.mcpNames(selected, null),
        )
    }

    @Test
    fun refreshedGrantsDropRevokedAndPromotedMcpsButKeepExplicitOptOuts() {
        val current = DirectOptions()
        current.addMcps(
            JSONObject("{\"required\":[\"promoted\"],\"optional\":[\"remote\",\"new\"]}"),
            JSONArray(
                "[{\"id\":\"promoted\",\"name\":\"Required\"},{\"id\":\"remote\",\"name\":\"Remote\"},{\"id\":\"new\",\"name\":\"New\"}]"
            ),
        )
        val local = JSONArray("[\"revoked\",\"promoted\",\"remote\"]")
        assertEquals("[\"remote\"]", current.reconcile(local).toString())
        assertEquals("[\"revoked\",\"promoted\",\"remote\"]", local.toString())
        assertEquals("[]", current.reconcile(JSONArray()).toString())
        assertNull(current.reconcile(null))
        assertEquals(
            "[\"remote\"]",
            current
                .selection("windows", 0, mutableListOf<String>("revoked", "promoted", "remote"))
                .getJSONArray("optional_mcps")
                .toString(),
        )
    }

    @Test
    fun engineerRunsOnFactoryWithoutAnyOnlineRunnerOrCheckout() {
        val flow =
            IntentFlow(
                JSONObject()
                    .put(
                        "server_capabilities",
                        JSONArray().put(DirectOptions.FACTORY_ENGINEER_CAPABILITY),
                    )
                    .put("runners", JSONArray())
            )
        assertTrue(DirectOptions.factoryEngineer(flow, true))
        assertFalse(DirectOptions.factoryEngineer(flow, false))
        assertFalse(DirectOptions.factoryEngineer(IntentFlow(JSONObject()), true))
        val choices = DirectOptions.factoryEngineerRunners()
        assertEquals(1, choices.size.toLong())
        assertEquals("Factory", choices.get(0).getString("name"))
        assertEquals(
            DirectOptions.FACTORY_EXECUTOR_ID,
            DirectOptions()
                .selection(choices.get(0).getString("id"), 0, mutableListOf<String>())
                .getString("runner_id"),
        )
    }

    @Test
    fun chatsOfferOnlineCapableRunnersWithoutCheckoutBindings() {
        val runner =
            JSONObject()
                .put("id", "bound")
                .put("connection", "online")
                .put("opencode", JSONObject().put("status", "ready"))
                .put("capabilities", JSONArray().put("direct-sessions-v1"))
        val unbound = JSONObject(runner.toString()).put("id", "unbound")
        val offline =
            JSONObject(runner.toString()).put("id", "offline").put("connection", "unreachable")
        val metadata = JSONObject().put("id", "project")
        val view =
            IntentFlow(
                JSONObject()
                    .put("projects", JSONArray().put(metadata))
                    .put("runners", JSONArray().put(runner).put(unbound).put(offline))
            )
        val detail =
            JSONObject()
                .put("id", "project")
                .put(
                    "runner_bindings",
                    JSONObject().put("bound", JSONObject()).put("offline", JSONObject()),
                )

        assertEquals(2, DirectOptions.runners(view, metadata, null).size.toLong())
        val choices = DirectOptions.runners(view, detail, null)
        assertEquals(2, choices.size.toLong())
        val selection =
            DirectOptions()
                .selection(choices.get(1).getString("id"), 0, mutableListOf<String>())
                .getString("runner_id")
        assertEquals("unbound", selection)
        val release =
            JSONObject()
                .put(
                    "runners",
                    JSONArray().put(JSONObject().put("id", "bound").put("agent_ready", false)),
                )
        assertTrue(DirectOptions.runners(view, detail, release).isEmpty())
    }

    @Test
    fun chatsStillRequireNativeReadinessAndChatCapability() {
        val ready =
            JSONObject()
                .put("id", "ready")
                .put("connection", "online")
                .put("opencode", JSONObject().put("status", "ready"))
                .put("capabilities", JSONArray().put("direct-sessions-v1"))
        val unsupported =
            JSONObject(ready.toString()).put("id", "unsupported").put("capabilities", JSONArray())
        val unavailable =
            JSONObject(ready.toString())
                .put("id", "unavailable")
                .put("opencode", JSONObject().put("status", "unavailable"))
        val view =
            IntentFlow(
                JSONObject()
                    .put("runners", JSONArray().put(ready).put(unsupported).put(unavailable))
            )
        val choices = DirectOptions.runners(view, JSONObject(), null)
        assertEquals(1, choices.size.toLong())
        assertEquals("ready", choices.get(0).getString("id"))
    }
}
