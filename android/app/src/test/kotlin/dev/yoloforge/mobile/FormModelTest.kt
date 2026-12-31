package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class FormModelTest {
    private fun model(schema: String, draft: JSONObject? = null) =
        FormModel(JSONArray(schema), draft)

    @Test
    fun numericDraftsKeepRawStringsAndAnswersRetainTypedNumbersAndBooleansAcrossRestore() {
        val schema =
            """[{"key":"count","type":"integer","default":3},{"key":"ratio","type":"number","default":1.5},{"key":"enabled","type":"boolean","default":true}]"""
        val form = model(schema)
        assertEquals("3", form.draft().getString("count"))
        assertEquals("1.5", form.draft().getString("ratio"))
        assertTrue(form.draft().getBoolean("enabled"))
        assertEquals(3L, form.answer().getLong("count"))
        assertEquals(1.5, form.answer().getDouble("ratio"), 0.0)
        assertEquals(form.answer().toString(), model(schema, form.draft()).answer().toString())
        form.text("count", "-8")
        form.text("ratio", "  -2.5e2 ")
        form.check("enabled", false)
        assertEquals(-8L, form.answer().getLong("count"))
        assertEquals(-250.0, form.answer().getDouble("ratio"), 0.0)
        assertFalse(form.answer().getBoolean("enabled"))
    }

    @Test
    fun conditionalVisibilityAndAnswersUseTypedValuesWithoutErasingHiddenDrafts() {
        val form =
            model(
                """[
            {"key":"count","type":"integer","default":3},
            {"key":"conditional","type":"string","required":true,"when":[{"key":"count","op":"eq","value":9}]},
            {"key":"retained","type":"string","default":"kept","when":[{"key":"count","op":"neq","value":9}]},
            {"key":"metadata","type":"string","hidden":true,"default":"server-owned"}
        ]"""
            )
        assertFalse(form.state.value.single { it.key == "conditional" }.visible)
        assertFalse(form.answer().has("conditional"))
        assertEquals("server-owned", form.answer().getString("metadata"))
        form.text("count", "9")
        assertTrue(form.state.value.single { it.key == "conditional" }.visible)
        assertFalse(form.state.value.single { it.key == "retained" }.visible)
        assertEquals("kept", form.draft().getString("retained"))
        failure("Pflichtfeld fehlt: conditional") { form.answer() }
        form.text("conditional", "ready")
        assertFalse(form.answer().has("retained"))
        assertEquals("ready", form.answer().getString("conditional"))
    }

    @Test
    fun multiselectPreservesOptionOrderAndDeduplicatesCustomNewlineValues() {
        val form =
            model(
                """[{"key":"features","type":"multiselect","required":true,"custom":true,
            "options":[{"value":"mouse","label":"Maussteuerung"},{"value":"mouse","label":"Duplikat"},{"value":"keys","label":"Tasten"}],
            "default":["mouse","own"]}]"""
            )
        assertTrue(form.state.value.single().options[0].selected)
        assertFalse(form.state.value.single().options[1].selected)
        form.select("features", 1)
        form.select("features", 2)
        form.text("features", "own\r\nmouse\nsecond\nown\n")
        assertEquals(
            """["mouse","keys","own","second"]""",
            form.answer().getJSONArray("features").toString(),
        )
        assertEquals(form.answer().toString(), form.draft().toString())
    }

    @Test
    fun pickersRetainRawSchemaValueTypesAndNumericEqualityChoosesTheLastMatchingOption() {
        val form =
            model(
                """[{"key":"selection","type":"string","default":2,
            "options":[{"value":1,"label":"One"},{"value":2.0,"label":"Two"},{"value":2,"label":"Duplicate Two"}]}]"""
            )
        assertTrue(form.state.value.single().options[2].selected)
        assertEquals(2, form.answer().getInt("selection"))
        assertTrue(form.draft().get("selection") is Number)
        form.select("selection", 0)
        assertEquals(1, form.answer().getInt("selection"))
    }

    @Test
    fun suggestionsChangeOnlyTheRawFieldAndDoNotCoerceStringAnswers() {
        val form =
            model(
                """[{"key":"name","type":"string","custom":true,"options":[{"value":42,"label":"Answer","description":"Details"}]}]"""
            )
        assertEquals("Answer — Details", form.state.value.single().options.single().label)
        form.select("name", 0)
        assertEquals("42", form.answer().getString("name"))
    }

    @Test
    fun validationKeepsUnicodeCodePointLengthNumericBoundsAndSelectionLimits() {
        val form =
            model(
                """[
            {"key":"name","type":"string","required":true,"minLength":1,"maxLength":1},
            {"key":"number","type":"number","minimum":-2,"maximum":2},
            {"key":"choices","type":"multiselect","required":true,"maxItems":1,"custom":true}
        ]"""
            )
        form.text("name", "😀")
        form.text("number", "1.25")
        form.text("choices", "one")
        assertEquals("😀", form.answer().getString("name"))
        form.text("number", "Infinity")
        failure("number: gueltigen Wert eingeben") { form.answer() }
        form.text("number", "3")
        failure("Zahl ausserhalb des Bereichs: number") { form.answer() }
        form.text("number", "0")
        form.text("choices", "one\ntwo")
        failure("Anzahl der Auswahlwerte ungueltig: choices") { form.answer() }
        form.text("choices", "one")
        form.text("name", "😀x")
        failure("Textlaenge ungueltig: name") { form.answer() }
    }

    @Test
    fun invalidRawNumericDraftIsRetainedWithoutBeingAcceptedAsATypedAnswer() {
        val form = model("""[{"key":"count","title":"Count","type":"integer"}]""")
        form.text("count", "9223372036854775808")
        assertEquals("9223372036854775808", form.draft().getString("count"))
        failure("Count: gueltigen Wert eingeben") { form.answer() }
    }

    @Test
    fun malformedAndUnsupportedSchemaNeverProducesAPartiallyUsableForm() {
        failure("Doppelter Feldschluessel") {
            model("""[{"key":"a","type":"string"},{"key":"a","type":"number"}]""")
        }
        failure("Feldtyp object bitte in OpenCode beantworten") {
            model("""[{"key":"a","type":"object"}]""")
        }
        failure("Unbekannte Formularbedingung") {
            model("""[{"key":"a","type":"string","when":[{"key":"b","op":"gt","value":1}]}]""")
        }
        val many = JSONArray()
        repeat(65) { many.put(JSONObject().put("key", "field$it").put("type", "string")) }
        failure("Zu viele Formularfelder") { FormModel(many, null) }
    }

    private fun failure(message: String, operation: () -> Unit) {
        try {
            operation()
            fail("Expected: $message")
        } catch (failure: Exception) {
            assertEquals(message, failure.message)
        }
    }
}
