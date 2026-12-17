package dev.yoloforge.mobile;

import java.util.List;
import java.util.Set;
import org.junit.Test;
import static org.junit.Assert.*;

public class OverviewPreviewCacheTest {
    @Test public void snapshotRefreshKeepsPreviewVisibleUntilReplacementArrives(){
        var cache=new OverviewPreviewCache<List<String>>();
        cache.put("run",List.of("OpenCode arbeitet"));
        assertTrue(cache.isFresh("run"));

        cache.invalidate(Set.of("run"));
        assertEquals(List.of("OpenCode arbeitet"),cache.get("run"));
        assertFalse(cache.isFresh("run"));
        // Another refresh or a failed read must not erase the visible preview.
        cache.invalidate(Set.of("run"));
        assertEquals(List.of("OpenCode arbeitet"),cache.get("run"));

        cache.put("run",List.of("Fertig"));
        assertEquals(List.of("Fertig"),cache.get("run"));
        assertTrue(cache.isFresh("run"));
    }

    @Test public void successfulEmptyTranscriptReplacesOldPreview(){
        var cache=new OverviewPreviewCache<List<String>>();
        cache.put("run",List.of("Alter Text"));
        cache.invalidate(Set.of("run"));
        cache.put("run",List.of());
        assertEquals(List.of(),cache.get("run"));
        assertTrue(cache.isFresh("run"));
    }

    @Test public void removedCommandsAndDisconnectedFactoryDoNotKeepPreviews(){
        var cache=new OverviewPreviewCache<List<String>>();
        cache.put("old",List.of("Alter Text"));
        cache.put("current",List.of("Aktueller Text"));
        cache.invalidate(Set.of("current"));
        assertNull(cache.get("old"));
        assertFalse(cache.isFresh("old"));
        assertNotNull(cache.get("current"));
        cache.clear();
        assertNull(cache.get("current"));
        assertFalse(cache.isFresh("current"));
    }
}
