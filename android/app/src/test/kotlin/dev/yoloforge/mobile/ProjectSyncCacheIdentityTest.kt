package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectSyncCacheIdentityTest {
    @Test
    fun structurallyEqualReadCannotCompleteOrDisplaceThePendingRequest() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val pending = requireNotNull(cache.begin())
        val other = ProjectSyncCache.Read(ProjectSyncCache.Scope("project", "boot"))
        assertEquals(pending, other)
        val response = JSONObject().put("boot_id", "boot")
        assertFalse(cache.complete(other, response))
        assertNull(cache.status("project"))
        assertNull(cache.begin())
        assertTrue(cache.complete(pending, response))
        assertSame(response, cache.status("project"))
    }

    @Test
    fun clearingScopeRejectsAnOutstandingReplyAndDoesNotStartAnotherRead() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val pending = cache.begin()
        cache.select(null, "boot")
        assertFalse(cache.complete(pending, JSONObject().put("boot_id", "boot")))
        assertNull(cache.begin())
        assertNull(cache.status("project"))
        assertFalse(cache.failed("project"))
    }
}
