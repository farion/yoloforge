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
        form.state.fields.first().text = "-8"
        form.state.fields[1].text = "  -2.5e2 "
        form.state.fields[2].checked = false
        assertEquals(-8L, form.answer().getLong("count"))
        assertEquals(-250.0, form.answer().getDouble("ratio"), 0.0)
        assertFalse(form.answer().getBoolean("enabled"))
    }

    @Test
    fun pickersRetainRawSchemaValueTypesAndNumericEqualityChoosesTheLastMatchingOption() {
        val form =
            model(
                """[{"key":"selection","type":"string","default":2,
            "options":[{"value":1,"label":"One"},{"value":2.0,"label":"Two"},{"value":2,"label":"Duplicate Two"}]}]"""
            )
        assertEquals(2, form.state.fields.single().index)
        assertEquals(2, form.answer().getInt("selection"))
        assertTrue(form.draft().get("selection") is Number)
        form.state.fields.single().select(0)
        assertEquals(1, form.answer().getInt("selection"))
    }

    @Test
    fun invalidRawNumericDraftIsRetainedWithoutBeingAcceptedAsATypedAnswer() {
        val form = model("""[{"key":"count","title":"Count","type":"integer"}]""")
        form.state.fields.first().text = "9223372036854775808"
        assertEquals("9223372036854775808", form.draft().getString("count"))
        assertEquals(
            "Count: gueltigen Wert eingeben",
            assertThrows(IllegalArgumentException::class.java) { form.answer() }.message,
        )
    }

    @Test
    fun explicitNullOverridesDefaultAndRestoredSelectionsKeepTheirWireType() {
        val schema =
            """[
            {"key":"n","type":"integer","default":3},
            {"key":"tags","type":"multiselect","options":[{"value":"a"}],"custom":true,
             "when":[{"key":"n","op":"eq","value":null}]}
        ]"""
        val form = model(schema, JSONObject("""{"n":null,"tags":["a","b"]}"""))
        assertEquals("", form.draft().getString("n"))
        assertFalse(form.answer().has("n"))
        assertEquals("""["a","b"]""", form.answer().getJSONArray("tags").toString())
        form.state.fields.first().text = "1"
        assertFalse(form.answer().has("tags"))
        assertEquals("""["a","b"]""", form.draft().getJSONArray("tags").toString())
    }

    @Test
    fun malformedOptionsAreNotSkipped() {
        assertThrows(org.json.JSONException::class.java) {
            model("""[{"key":"x","type":"string","options":[false]}]""")
        }
    }
}
