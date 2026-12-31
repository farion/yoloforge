package dev.yoloforge.mobile

import kotlinx.coroutines.test.runTest
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectValueJsonTest {
    @Test
    fun readProjectsTheResponseOffTheCallingThread() = runTest {
        val caller = Thread.currentThread()
        val data = readProjectValues {
            assertNotSame(caller, Thread.currentThread())
            JSONObject(
                """
                {
                  "agents": ["merger", "integrator"],
                  "workflows": ["release"],
                  "entries": [
                    null,
                    {"kind": "future", "key": "SKIP"},
                    {"kind": "value", "key": "PLAIN", "value": "line one\nline two",
                     "description": "Originaltext", "shadows_factory": true},
                    {"kind": "secret", "key": "TOKEN", "value": "fixture",
                     "grants": {"agents": ["integrator"], "workflows": ["release"]}}
                  ]
                }
                """
                    .trimIndent()
            )
        }
        assertEquals(
            ProjectValueGrants(listOf("merger", "integrator"), listOf("release")),
            data.catalog,
        )
        assertEquals(listOf("PLAIN", "TOKEN"), data.entries.map { it.key })
        val (plain, secret) = data.entries
        assertEquals(ProjectValueKind.VALUE, plain.kind)
        assertEquals("line one\nline two", plain.value)
        assertEquals("Originaltext", plain.description)
        assertTrue(plain.shadowsFactory)
        assertEquals(ProjectValueKind.SECRET, secret.kind)
        assertTrue(secret.value.isEmpty())
        assertEquals(ProjectValueGrants(listOf("integrator"), listOf("release")), secret.grants)
    }

    @Test
    fun jsonPreservesWireKeysAndOmitsOnlyAnUntouchedSecret() {
        val kind = ProjectValueKind.SECRET
        val grants = ProjectValueGrants(listOf("reviewer"), listOf("release"))
        val entry = ProjectValueEntry(kind, "TOKEN", "  original  ", grants = grants)
        val editor = ProjectValueEditor(grants, entry, kind)
        val body = editor.submission().toJson()
        assertEquals("TOKEN", body.getString("key"))
        assertEquals("secret", body.getString("kind"))
        assertEquals("  original  ", body.getString("description"))
        assertFalse(body.has("value"))
        assertEquals(
            """["reviewer"]""",
            body.getJSONObject("grants").getJSONArray("agents").toString(),
        )
        assertEquals(
            """["release"]""",
            body.getJSONObject("grants").getJSONArray("workflows").toString(),
        )
        editor.replaceSecret(true)
        editor.value = " \r\nfixture "
        assertTrue(editor.value == editor.submission().toJson().getString("value"))
        val ordinary =
            ProjectValueEditor(grants, null, ProjectValueKind.VALUE).submission().toJson()
        assertEquals("value", ordinary.getString("kind"))
        assertEquals("", ordinary.getString("value"))
    }
}
