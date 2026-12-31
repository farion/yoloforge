package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ProjectAutomationListContractTest {
    @Test
    fun taskUpdatesAcceptReadOnlyTimelineEntriesWithoutChangingThem() {
        val tasks = ProjectAutomation.TaskList()
        val view = JSONObject()
        val empty: List<ProjectAutomation.TimelineEntry> = emptyList()
        assertTrue(tasks.update(view, empty, emptyList()).isEmpty())

        val entry =
            ProjectAutomation.TimelineEntry(
                "git_operations",
                JSONObject().put("sequence", 1),
                1L,
                "git/1",
            )
        val entries: List<ProjectAutomation.TimelineEntry> = listOf(entry)
        val result = tasks.update(view, entries, emptyList())

        assertEquals(1, result.size)
        assertEquals(listOf(entry), result.single().steps.values.toList())
        assertEquals(listOf(entry), entries)
    }

    @Test
    fun anotherPageUpdatesTheExistingTaskWithoutRecreatingItsHistory() {
        val tasks = ProjectAutomation.TaskList()
        val first = JSONObject("""{"git_operations":[{"sequence":1,"batch":1,"started_ms":1}]}""")
        val second = JSONObject("""{"git_operations":[{"sequence":2,"batch":1,"started_ms":2}]}""")

        val task = tasks.update(first, ProjectAutomation.timeline(first), emptyList()).single()
        val updated = tasks.update(second, ProjectAutomation.timeline(second), emptyList()).single()

        assertSame(task, updated)
        assertEquals(listOf(1L, 2L), updated.steps.values.map { it.time })
    }

    @Test
    fun lateCommandOwnershipKeepsExistingIntegrationTaskAndMergesItsTranscript() {
        val tasks = ProjectAutomation.TaskList()
        val message = ConversationHistory.Message("repair", JSONObject("""{"id":"answer"}"""), 1, 1)
        tasks.update(JSONObject(), emptyList(), listOf(message))
        val first = JSONObject("""{"tasks":[{"integration":7,"progress":{"status":"proposed"}}]}""")
        val integration = tasks.update(first, emptyList(), emptyList()).last()
        val next =
            JSONObject(
                """{"tasks":[{"integration":7,"commands":["repair"],"progress":{"status":"integrated"}}]}"""
            )

        val updated = tasks.update(next, emptyList(), emptyList()).single()

        assertSame(integration, updated)
        assertEquals(listOf(message), updated.orderedMessages())
        assertTrue(updated.complete())
    }
}
