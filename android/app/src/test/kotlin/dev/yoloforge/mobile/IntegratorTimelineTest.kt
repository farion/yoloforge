package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class IntegratorTimelineTest {
    @Test
    fun flatHistoryKeepsEveryCommandAcrossBatchesPagesAndUpdates() {
        val cache = ProjectAutomation.TaskList()
        fun git(sequence: Long, action: String) =
            JSONObject()
                .put("sequence", sequence)
                .put("integration", 7)
                .put("batch", 1)
                .put("started_ms", sequence)
                .put("finished_ms", sequence + 1)
                .put("exit_code", 0)
                .put("arguments", JSONArray().put(action))
        fun page(vararg rows: JSONObject) =
            JSONObject().put("git_operations", JSONArray(rows.toList()))
        val fetch = git(1, "fetch")
        val status = git(2, "status")
        val merge = git(4, "merge-tree")
        for (page in listOf(page(status, merge), page(fetch), page(status, merge))) {
            cache.update(page, ProjectAutomation.timeline(page), emptyList())
        }
        val entries = ProjectAutomation.flatSteps(cache.tasks.values.toList())
        assertEquals(listOf(1L, 2L, 4L), entries.map { it.value.optLong("sequence") })
        assertEquals(
            listOf("Git fetch", "Git status", "Git Merge"),
            entries.map { IntegrationPresentation.gitTitle(it.value) },
        )
        assertTrue(entries.all { IntegrationPresentation.gitStatus(it.value) == "Erfolgreich" })
    }

    @Test
    fun configuredGitCommandsKeepTheirOperationName() {
        val configured =
            JSONObject()
                .put(
                    "arguments",
                    JSONArray(
                        listOf(
                            "-c",
                            "user.name=Factory",
                            "-c",
                            "user.email=factory@example.test",
                            "-c",
                            "commit.gpgsign=false",
                            "merge-base",
                            "--is-ancestor",
                            "a",
                            "b",
                        )
                    ),
                )
                .put("exit_code", 1)
        assertEquals("Git merge-base", IntegrationPresentation.gitTitle(configured))
        assertEquals("Kein Vorfahr (Exit 1)", IntegrationPresentation.gitStatus(configured))
    }
}
