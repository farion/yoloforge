package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntentDraftStateTest {
    @Test
    fun dependenciesPreserveOrderAndExplicitRemovalAcrossLocalSaves() {
        assertFalse(draft().toJson().has("depends_on"))
        val selected = draft().copy(dependencies = listOf("c", "d"))
        val saved = selected.toJson().getJSONArray("depends_on")
        assertEquals("c", saved.getString(0))
        assertEquals("d", saved.getString(1))
        val cleared = selected.copy(dependencies = emptyList()).toJson()
        assertEquals(0, cleared.getJSONArray("depends_on").length())
    }

    private fun draft() =
        IntentDraftState(
            " \r\nlast edit\tä ",
            listOf(JSONObject().put("data", "original")),
            listOf(JSONObject().put("name", "f").put("custom", 7)),
            true,
            null,
            "",
            false,
            null,
            null,
            null,
            null,
        )

    @Test
    fun legacyDraftFieldsAndLastEditArePreservedWithoutNewIdentifiers() {
        val state = draft()
        val body = state.toJson()
        assertEquals(state.text, body.getString("prompt"))
        assertEquals("original", body.getJSONArray("images").getJSONObject(0).getString("data"))
        assertEquals(7, body.getJSONArray("files").getJSONObject(0).getInt("custom"))
        assertTrue(body.getBoolean("include_project_knowledge"))
        assertTrue(body.has("requested_runner"))
        assertTrue(body.isNull("requested_runner"))
        for (absent in
            listOf(
                "request_id",
                "grill_me",
                "implementer",
                "local_mcps",
                "ticket",
                "edit_token",
            )) assertFalse(absent, body.has(absent))
    }

    @Test
    fun explicitClearedOptionsRemainJsonNullRatherThanBecomingAbsent() {
        val body = draft().copy(optionsChanged = true, grillMe = false).toJson()
        assertTrue(body.has("implementer"))
        assertTrue(body.isNull("implementer"))
        assertTrue(body.has("local_mcps"))
        assertTrue(body.isNull("local_mcps"))
        assertTrue(body.has("grill_me"))
        assertFalse(body.getBoolean("grill_me"))
    }

    @Test
    fun selectedRunnerModelAndMcpsAreNotReconciledOrLoadedDuringSerialization() {
        val model = JSONObject().put("model", "chosen").put("access_id", "a")
        val mcps = JSONArray(listOf("offline-catalog-id"))
        val body =
            draft().copy(optionsChanged = true, runner = "r", model = model, mcps = mcps).toJson()
        assertEquals("r", body.getString("requested_runner"))
        assertEquals(model.toString(), body.getJSONObject("implementer").toString())
        assertEquals(mcps.toString(), body.getJSONArray("local_mcps").toString())
    }

    @Test
    fun editTicketAndTokenArePreservedInTheExistingDraftEnvelope() {
        val ticket = JSONObject().put("id", "t").put("revision", 8).put("extra", true)
        val body = draft().copy(ticket = ticket, editToken = "token").toJson()
        assertEquals(ticket.toString(), body.getJSONObject("ticket").toString())
        assertEquals("token", body.getString("edit_token"))
    }

    @Test
    fun keyPriorityAndLegacyFormatsRemainExact() {
        val ticket = JSONObject().put("id", "t")
        assertEquals(
            "direct-intent-draft:https://f:d",
            IntentDraftState.key("https://f", "p", "d", ticket),
        )
        assertEquals(
            "intent-edit:https://f:t",
            IntentDraftState.key("https://f", "p", null, ticket),
        )
        assertEquals("draft:https://f:p", IntentDraftState.key("https://f", "p", null, null))
        assertEquals("draft:https://f:null", IntentDraftState.key("https://f", null, null, null))
        assertEquals("intent-edit:https://f:t", IntentDraftState.editKey("https://f", "t"))
    }
}
