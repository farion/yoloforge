package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseFormStateTest {
    private fun field(json: String) = JSONObject(json)

    private fun state(
        fields: List<JSONObject>,
        selection: Boolean = true,
        preferred: String? = "two",
    ) =
        ReleaseFormState(
            fields,
            listOf(field("""{"id":"one","name":"One"}"""), field("""{"id":"two","name":"Two"}""")),
            selection,
            preferred,
        )

    @Test
    fun defaultsAndOptionalTriStateKeepTheExistingProtocolTypes() {
        val form =
            state(
                listOf(
                    field("""{"key":"required","kind":"checkbox","required":true}"""),
                    field("""{"key":"optional","kind":"checkbox"}"""),
                    field("""{"key":"set","kind":"checkbox","default":false}"""),
                    field("""{"key":"choice","kind":"choice","options":["a","b"],"default":"b"}"""),
                    field("""{"key":"number","kind":"number","default":4}"""),
                )
            )
        val values = requireNotNull(form.values())
        assertFalse(values.getBoolean("required"))
        assertTrue(values.isNull("optional"))
        assertFalse(values.getBoolean("set"))
        assertEquals("b", values.getString("choice"))
        assertEquals(4L, values.getLong("number"))
        form.choices["optional"] = false
        assertFalse(requireNotNull(form.values()).getBoolean("optional"))
        assertEquals("two", form.runnerId())
    }

    @Test
    fun lastTextEditIsCanonicalAndInvalidSubmissionKeepsEveryInput() {
        val form =
            state(
                listOf(
                    field("""{"key":"title","kind":"text","required":true}"""),
                    field("""{"key":"amount","kind":"number","required":true}"""),
                )
            )
        form.text.getValue("title").edit { replace(0, length, "Letzte Eingabe") }
        form.text.getValue("amount").edit { replace(0, length, "NaN") }
        assertNull(form.values())
        assertEquals("Ungültiger Wert", form.errors["amount"])
        assertEquals("Letzte Eingabe", form.text.getValue("title").text.toString())
        assertEquals("NaN", form.text.getValue("amount").text.toString())
        form.text.getValue("amount").edit { replace(0, length, "-2.5") }
        val values = requireNotNull(form.values())
        assertEquals("Letzte Eingabe", values.getString("title"))
        assertEquals(-2.5, values.getDouble("amount"), 0.0)
        assertTrue(form.errors.isEmpty())
    }

    @Test
    fun missingRequiredChoiceCannotLeakAnUnlistedDefault() {
        val form =
            state(
                listOf(
                    field(
                        """{"key":"choice","kind":"choice","required":true,"options":["a"],"default":"unknown"}"""
                    )
                )
            )
        assertNull(form.values())
        assertEquals("Pflichtfeld", form.errors["choice"])
        form.choices["choice"] = "a"
        assertEquals("a", requireNotNull(form.values()).getString("choice"))
    }

    @Test
    fun absentOrDisabledRunnerSelectionPreservesNullAndFallbackRules() {
        assertNull(state(emptyList(), selection = false).runnerId())
        assertEquals("one", state(emptyList(), preferred = "missing").runnerId())
        assertNull(ReleaseFormState(emptyList(), emptyList(), true, null).runnerId())
    }

    @Test
    fun discardGuardTracksEveryInputAndStopsGuardingAfterReverting() {
        val form =
            state(
                listOf(
                    field("""{"key":"title","kind":"text","default":"Original"}"""),
                    field("""{"key":"flag","kind":"checkbox"}"""),
                    field("""{"key":"choice","kind":"choice","options":["a","b"],"default":"a"}"""),
                )
            )
        assertFalse(form.hasChanges())
        form.text.getValue("title").edit { replace(0, length, "Neu") }
        assertTrue(form.hasChanges())
        form.text.getValue("title").edit { replace(0, length, "Original") }
        assertFalse(form.hasChanges())
        form.choices["flag"] = false
        assertTrue(form.hasChanges())
        form.choices["flag"] = JSONObject.NULL
        assertFalse(form.hasChanges())
        form.choices["choice"] = "b"
        assertTrue(form.hasChanges())
        form.choices["choice"] = "a"
        assertFalse(form.hasChanges())
        form.runnerIndex = 0
        assertTrue(form.hasChanges())
        form.runnerIndex = 1
        assertFalse(form.hasChanges())
    }

    @Test
    fun validationErrorsAndInactiveRunnerSelectionAreNotUnsavedChanges() {
        val form =
            state(
                listOf(field("""{"key":"title","kind":"text","required":true}""")),
                selection = false,
            )
        assertNull(form.values())
        assertFalse(form.hasChanges())
        form.runnerIndex = 0
        assertFalse(form.hasChanges())
    }
}
