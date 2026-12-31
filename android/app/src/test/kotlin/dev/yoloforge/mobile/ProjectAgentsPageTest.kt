package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class ProjectAgentsPageTest {
    @Test
    fun repeatedMetadataUpdatesKeepTheInitialReadAndThenTheLoadedPage() {
        val page = ProjectAgentsPage("project", true)
        repeat(6) {
            assertTrue(page.matches("project", true))
            assertTrue(page.initialReadPending)
        }
        page.readFinished()
        repeat(6) {
            assertTrue(page.matches("project", true))
            assertFalse(page.initialReadPending)
        }
    }

    @Test
    fun projectAndConnectionChangesRequireANewPage() {
        val page = ProjectAgentsPage("project", true)
        assertFalse(page.matches("other", true))
        assertFalse(page.matches(null, true))
        assertFalse(page.matches("project", false))
        val offline = ProjectAgentsPage("project", false)
        assertFalse(offline.initialReadPending)
        assertTrue(offline.matches("project", false))
        assertFalse(offline.matches("project", true))
    }
}
