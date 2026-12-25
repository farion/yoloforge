package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ProjectSyncCacheTest {
    @Test
    fun initialFailureEndsLoadingAndRetryCanRecover() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        assertTrue(cache.complete(cache.begin(), null))
        assertTrue(cache.failed("project"))
        assertNull(cache.status("project"))
        assertTrue(
            cache.complete(
                cache.begin(),
                ProjectSyncCacheTest.Companion.status("boot", "first")
            )
        )
        assertFalse(cache.failed("project"))
        cache.select("other", "boot")
        assertFalse(cache.failed("other"))
    }

    @Test
    fun sameScopePreservesStatusAndAcceptsAnInFlightUpdate() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val initial = ProjectSyncCacheTest.Companion.status("boot", "first")
        assertTrue(cache.complete(cache.begin(), initial))
        val read = cache.begin(1)
        // A different view can replace the snapshot without changing the scope.
        cache.select("project", "boot")
        assertSame(initial, cache.status("project"))
        assertNull(cache.begin())
        val updated = ProjectSyncCacheTest.Companion.status("boot", "second")
        assertTrue(cache.complete(read, updated))
        assertSame(updated, cache.status("project"))
        assertFalse(cache.complete(cache.begin(2), null))
        assertFalse(
            cache.complete(
                cache.begin(2),
                ProjectSyncCacheTest.Companion.status("old-boot", "stale")
            )
        )
        assertSame(updated, cache.status("project"))
    }

    @Test
    fun scopeChangesDiscardStateAndRejectLateRepliesEvenAfterSwitchingBack() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        val initial = ProjectSyncCacheTest.Companion.status("boot", "first")
        assertTrue(cache.complete(cache.begin(), initial))
        val oldProject = cache.begin(1)
        cache.select("other", "boot")
        assertNull(cache.status("project"))
        assertNull(cache.status("other"))
        cache.select("project", "boot")
        val oldFactory = cache.begin()
        assertFalse(cache.complete(oldProject, initial))
        assertNull(cache.begin())
        cache.select("project", "new-boot")
        val current = cache.begin()
        assertFalse(cache.complete(oldFactory, initial))
        assertNull(cache.status("project"))
        val updated = ProjectSyncCacheTest.Companion.status("new-boot", "second")
        assertTrue(cache.complete(current, updated))
        assertSame(updated, cache.status("project"))
    }

    @Test
    fun changingCopiesPageDropsThePreviousPageAndRejectsLateReplies() {
        val cache = ProjectSyncCache()
        cache.select("project", "boot")
        assertTrue(
            cache.complete(
                cache.begin(),
                ProjectSyncCacheTest.Companion.status("boot", "first")
                    .put("copies", JSONObject().put("next", "cursor"))
            )
        )
        val previous = cache.begin(1)
        cache.showTargetsAfter("cursor")
        assertEquals("cursor", cache.targetCursor())
        assertFalse(requireNotNull(cache.status("project")).has("copies"))
        assertFalse(
            cache.complete(
                previous,
                ProjectSyncCacheTest.Companion.status("boot", "stale")
            )
        )
        assertTrue(
            cache.complete(
                cache.begin(),
                ProjectSyncCacheTest.Companion.status("boot", "first").put("copies", JSONObject())
            )
        )
        cache.select("other", "boot")
        assertEquals("", cache.targetCursor())
    }

    companion object {
        private fun status(bootId: String?, head: String?): JSONObject {
            return JSONObject().put("boot_id", bootId).put("state", JSONObject().put("head", head))
        }

    }
}
