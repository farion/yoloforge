package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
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
}
