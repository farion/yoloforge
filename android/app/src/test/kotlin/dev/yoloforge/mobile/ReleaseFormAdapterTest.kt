package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseFormAdapterTest {
    private fun field(json: String) = JSONObject(json)

    private fun state(fields: List<JSONObject>) =
        releaseForm(
            fields,
            listOf(field("""{"id":"one","name":"One"}"""), field("""{"id":"two","name":"Two"}""")),
            runnerSelection = true,
            preferredRunner = "two",
        )

    @Test
    fun unsetFieldsArePresentAsNullWhileFalseAndEmptyOptionsAreValues() {
        val form =
            state(
                listOf(
                    field("""{"key":"absent","kind":"checkbox"}"""),
                    field("""{"key":"null","kind":"checkbox","default":null}"""),
                    field("""{"key":"false","kind":"checkbox","default":false}"""),
                    field("""{"key":"blank","kind":"text","default":null}"""),
                    field("""{"key":"empty","kind":"choice","options":[""],"default":""}"""),
                    field("""{"key":"unknown","kind":"choice","options":["x"],"default":"y"}"""),
                )
            )
        val values = requireNotNull(form.values())
        for (key in listOf("absent", "null", "blank", "unknown")) {
            assertSame(JSONObject.NULL, values.get(key))
        }
        assertEquals(false, values.get("false"))
        assertEquals("", values.get("empty"))
    }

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
        assertEquals(4L, values.get("number"))
        form.checks["optional"] = false
        assertFalse(requireNotNull(form.values()).getBoolean("optional"))
        assertEquals("two", form.runnerId())
    }
}
