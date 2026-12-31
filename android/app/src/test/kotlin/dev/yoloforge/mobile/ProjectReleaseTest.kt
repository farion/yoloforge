package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectReleaseTest {
    @Test
    fun titleExplainsAutomaticTagAndKeepsExistingTags() {
        val run = JSONObject().put("status", "running").put("tag", " \t")
        assertEquals("Tag wird noch automatisch gesetzt …", ProjectRelease.title(run))
        for (key in arrayOf<String>("RESUME_TAG", "RELEASE_TAG", "TAG")) {
            run.put("attributes", JSONObject().put(key, "v1.2.3"))
            assertEquals("v1.2.3", ProjectRelease.title(run))
        }
        run.put("tag", "v2.0.0")
        assertEquals("v2.0.0", ProjectRelease.title(run))
        run.remove("tag")
        run.remove("attributes")
        for (status in arrayOf<String>("succeeded", "failed", "cancelled")) {
            run.put("status", status)
            assertEquals("Kein Tag gesetzt", ProjectRelease.title(run))
        }
    }

    @Test
    fun durationUsesOnlyTheRecordedTerminalInterval() {
        val run = JSONObject().put("status", "running").put("started_unix_ms", 10000)
        assertNull(ProjectRelease.duration(run))
        run.put("finished_unix_ms", 3671999)
        assertNull(ProjectRelease.duration(run))
        for (status in arrayOf<String>("succeeded", "failed", "cancelled")) {
            run.put("status", status)
            assertEquals("Dauer: 1 h 1 min 1 s", ProjectRelease.duration(run))
        }
        run.remove("finished_unix_ms")
        assertNull(ProjectRelease.duration(run))
        run.put("finished_unix_ms", 9999)
        assertNull(ProjectRelease.duration(run))
        val intervals = longArrayOf(999, 59000, 60000, 3600000, 90061000)
        val durations =
            arrayOf<String?>("0 s", "59 s", "1 min 0 s", "1 h 0 min 0 s", "25 h 1 min 1 s")
        for (i in intervals.indices) {
            run.put("finished_unix_ms", 10000 + intervals[i])
            assertEquals("Dauer: " + durations[i], ProjectRelease.duration(run))
        }
    }

    private fun definition(script: String?, manifest: String?): JSONObject {
        return JSONObject()
            .put("script", script)
            .put("manifest_blob", manifest)
            .put(
                "manifest",
                JSONObject()
                    .put(
                        "attributes",
                        JSONArray()
                            .put(
                                JSONObject()
                                    .put("key", "TEXT")
                                    .put("kind", "text")
                                    .put("default", "default")
                            )
                            .put(JSONObject().put("key", "NUMBER").put("kind", "number"))
                            .put(
                                JSONObject()
                                    .put("key", "CHOICE")
                                    .put("kind", "choice")
                                    .put("options", JSONArray().put("new"))
                                    .put("default", "new")
                            ),
                    ),
            )
    }

    @Test
    fun refreshKeepsCompatibleInputsWithoutMutatingServerDefinition() {
        val old = definition("one", "old")
        val next = definition("two", "new")
        val form =
            ProjectRelease.refreshedForm(
                old,
                next,
                JSONObject().put("TEXT", "keep").put("NUMBER", 12.5).put("CHOICE", "removed"),
            )
        val fields = form.getJSONObject("manifest").getJSONArray("attributes")
        assertEquals("keep", fields.getJSONObject(0).getString("default"))
        assertEquals(12.5, fields.getJSONObject(1).getDouble("default"), 0.0)
        assertEquals("new", fields.getJSONObject(2).getString("default"))
        assertEquals(
            "default",
            next
                .getJSONObject("manifest")
                .getJSONArray("attributes")
                .getJSONObject(0)
                .getString("default"),
        )
        assertEquals("two", form.getString("script"))
        assertEquals("new", form.getString("manifest_blob"))
    }

    @Test
    fun changedManifestRefreshesTheFormWithoutFilteringRunners() {
        val old = definition("same", "old")
        val next = definition("same", "new")
        val runner =
            JSONObject()
                .put("configuration", JSONObject().put("state", "ready").put("definition", next))
        assertFalse(ProjectRelease.sameDefinition(old, ProjectRelease.definition(runner)))
        assertTrue(ProjectRelease.sameDefinition(next, ProjectRelease.definition(runner)))
        assertFalse(ProjectRelease.sameDefinition(old, null))
    }
}
