package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectSyncEventReadsTest {
    @Test
    fun successfulReadsStayIdleUntilEventsOrTheVisibleScopeChange() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val status = JSONObject().put("boot_id", "boot")
        assertTrue(cache.complete(cache.begin(10), status))
        repeat(100) { assertNull(cache.begin(10)) }
        val changed = cache.begin(11)
        assertNotNull(changed)
        assertNull(cache.begin(12))
        // A change during a read is consumed by the next read, never lost.
        assertFalse(cache.complete(changed, status))
        assertNotNull(cache.begin(12))
    }

    @Test
    fun failureRetriesAndPaginationAndViewEntryStillLoad() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        cache.complete(cache.begin(10), null)
        val retry = cache.begin(10)
        assertNotNull(retry)
        val status = JSONObject().put("boot_id", "boot")
        cache.complete(retry, status)
        assertNull(cache.begin(10))
        val opened = cache.begin(10, compare = true)
        assertNotNull(opened)
        cache.complete(opened, status)
        cache.showTargetsAfter("next")
        assertNotNull(cache.begin(10, compare = true))
    }

    @Test
    fun localCopyReadFailuresRetryWithoutAnotherEvent() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val failedCopies = JSONObject().put("boot_id", "boot").put("copies_read_failed", true)
        cache.complete(cache.begin(10, compare = true), failedCopies)
        val retry = cache.begin(10, compare = true)
        assertNotNull(retry)
        cache.complete(retry, JSONObject().put("boot_id", "boot"))
        assertNull(cache.begin(10, compare = true))
    }
}
