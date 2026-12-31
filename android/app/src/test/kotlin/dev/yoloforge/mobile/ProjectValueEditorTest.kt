package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectValueEditorTest {
    private fun entry() =
        JSONObject()
            .put("key", "TOKEN")
            .put("description", "original")
            .put("value", "must not prefill secrets")

    @Test
    fun existingSecretIsNeverPrefilledOrSentUnlessReplacementWasChosen() {
        val editor = ProjectValueEditor(JSONObject(), entry(), "secret")
        assertEquals("", editor.value)
        assertFalse(editor.sendValue)
        assertFalse(editor.body().has("value"))
        assertTrue(editor.validate().isEmpty())
        editor.replace = true
        assertEquals("Secret fehlt.", editor.validate()["value"])
        editor.value = " \r\nexact\tvalue "
        assertEquals(editor.value, editor.body().getString("value"))
    }

    @Test
    fun grantAliasesRetainTheExactActiveIdsUntilExplicitlyToggled() {
        val choices =
            ValueGrantChoices.from(
                JSONArray(listOf("merger", "integrator", "orchestrator", "orchestrator-question")),
                JSONArray(listOf("integrator", "orchestrator-question")),
                true,
            )
        assertEquals(listOf("Integrator", "Orchestrator"), choices.map { it.label })
        assertEquals(
            """["integrator","orchestrator-question"]""",
            ValueGrantChoices.selected(choices).toString(),
        )
        val cleared = choices[0].toggle(false)
        assertFalse(cleared.selected)
        assertEquals(listOf("merger", "integrator"), cleared.toggle(true).activeIds)
    }

    @Test
    fun valueEditsPreserveOriginalKeyForTheRouteAndDoNotTrimPayload() {
        val editor = ProjectValueEditor(JSONObject(), entry(), "value")
        editor.key = "NEW_KEY"
        editor.description = "  Description  "
        editor.value = " a\r\nb\t "
        assertTrue(editor.validate().isEmpty())
        assertEquals("TOKEN", editor.oldKey)
        val body = editor.body()
        assertEquals("NEW_KEY", body.getString("key"))
        assertEquals("  Description  ", body.getString("description"))
        assertEquals(" a\r\nb\t ", body.getString("value"))
    }

    @Test
    fun newSecretRequiresAValidKeyDescriptionAndNonemptyValue() {
        val editor = ProjectValueEditor(JSONObject(), null, "secret")
        assertEquals(setOf("key", "description", "value"), editor.validate().keys)
        editor.key = "A".repeat(64)
        editor.description = "\u00a0"
        editor.value = " "
        assertTrue(editor.validate().isEmpty())
        for (invalid in listOf("A".repeat(65), "lowercase", "_KEY", "É", " KEY", "KEY\n")) {
            editor.key = invalid
            assertTrue(invalid, editor.validate().containsKey("key"))
        }
    }

    @Test
    fun workflowsKeepTheirOwnIdsAndAbsentCatalogsDoNotInventGrants() {
        val workflows =
            ValueGrantChoices.from(
                JSONArray(listOf("release", "custom")),
                JSONArray(listOf("custom")),
                false,
            )
        assertEquals(listOf("release", "custom"), workflows.map { it.label })
        assertEquals("""["custom"]""", ValueGrantChoices.selected(workflows).toString())
        assertTrue(ValueGrantChoices.from(null, null, true).isEmpty())
    }
}
