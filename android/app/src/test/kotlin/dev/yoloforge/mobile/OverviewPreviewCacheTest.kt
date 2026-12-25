package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test


class OverviewPreviewCacheTest {
    @Test
    fun snapshotRefreshKeepsPreviewVisibleUntilReplacementArrives() {
        val cache = OverviewPreviewCache<MutableList<String>>()
        cache.put("run", mutableListOf<String>("OpenCode arbeitet"))
        assertTrue(cache.isFresh("run"))

        cache.invalidate(mutableSetOf<String>("run"))
        assertEquals(mutableListOf<String>("OpenCode arbeitet"), cache.get("run"))
        assertFalse(cache.isFresh("run"))
        // Another refresh or a failed read must not erase the visible preview.
        cache.invalidate(mutableSetOf<String>("run"))
        assertEquals(mutableListOf<String>("OpenCode arbeitet"), cache.get("run"))

        cache.put("run", mutableListOf<String>("Fertig"))
        assertEquals(mutableListOf<String>("Fertig"), cache.get("run"))
        assertTrue(cache.isFresh("run"))
    }

    @Test
    fun successfulEmptyTranscriptReplacesOldPreview() {
        val cache = OverviewPreviewCache<MutableList<String>>()
        cache.put("run", mutableListOf<String>("Alter Text"))
        cache.invalidate(mutableSetOf<String>("run"))
        cache.put("run", mutableListOf<String>())
        assertEquals(mutableListOf<Any>(), cache.get("run"))
        assertTrue(cache.isFresh("run"))
    }

    @Test
    fun removedCommandsAndDisconnectedFactoryDoNotKeepPreviews() {
        val cache = OverviewPreviewCache<MutableList<String>>()
        cache.put("old", mutableListOf<String>("Alter Text"))
        cache.put("current", mutableListOf<String>("Aktueller Text"))
        cache.invalidate(mutableSetOf<String>("current"))
        assertNull(cache.get("old"))
        assertFalse(cache.isFresh("old"))
        assertNotNull(cache.get("current"))
        cache.clear()
        assertNull(cache.get("current"))
        assertFalse(cache.isFresh("current"))
    }
}

