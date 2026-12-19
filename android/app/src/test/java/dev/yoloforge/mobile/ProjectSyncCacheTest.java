package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ProjectSyncCacheTest {
    @Test public void initialFailureEndsLoadingAndRetryCanRecover()throws Exception{
        ProjectSyncCache cache=new ProjectSyncCache();cache.select("project","boot");
        assertTrue(cache.complete(cache.begin(),null));
        assertTrue(cache.failed("project"));
        assertNull(cache.status("project"));
        assertTrue(cache.complete(cache.begin(),status("boot","first")));
        assertFalse(cache.failed("project"));
        cache.select("other","boot");
        assertFalse(cache.failed("other"));
    }
    private static JSONObject status(String bootId, String head) throws Exception {
        return new JSONObject().put("boot_id",bootId).put("state",new JSONObject().put("head",head));
    }

    @Test public void sameScopePreservesStatusAndAcceptsAnInFlightUpdate() throws Exception {
        ProjectSyncCache cache=new ProjectSyncCache();
        cache.select("project","boot");
        JSONObject initial=status("boot","first");
        assertTrue(cache.complete(cache.begin(),initial));
        ProjectSyncCache.Read read=cache.begin();
        // A different view can replace the snapshot without changing the scope.
        cache.select("project","boot");
        assertSame(initial,cache.status("project"));
        assertNull(cache.begin());
        JSONObject updated=status("boot","second");
        assertTrue(cache.complete(read,updated));
        assertSame(updated,cache.status("project"));
        assertFalse(cache.complete(cache.begin(),null));
        assertFalse(cache.complete(cache.begin(),status("old-boot","stale")));
        assertSame(updated,cache.status("project"));
    }

    @Test public void scopeChangesDiscardStateAndRejectLateRepliesEvenAfterSwitchingBack() throws Exception {
        ProjectSyncCache cache=new ProjectSyncCache();
        cache.select("project","boot");
        JSONObject initial=status("boot","first");
        assertTrue(cache.complete(cache.begin(),initial));
        ProjectSyncCache.Read oldProject=cache.begin();
        cache.select("other","boot");
        assertNull(cache.status("project"));
        assertNull(cache.status("other"));
        cache.select("project","boot");
        ProjectSyncCache.Read oldFactory=cache.begin();
        assertFalse(cache.complete(oldProject,initial));
        assertNull(cache.begin());
        cache.select("project","new-boot");
        ProjectSyncCache.Read current=cache.begin();
        assertFalse(cache.complete(oldFactory,initial));
        assertNull(cache.status("project"));
        JSONObject updated=status("new-boot","second");
        assertTrue(cache.complete(current,updated));
        assertSame(updated,cache.status("project"));
    }

    @Test public void changingCopiesPageDropsThePreviousPageAndRejectsLateReplies() throws Exception {
        ProjectSyncCache cache=new ProjectSyncCache();
        cache.select("project","boot");
        assertTrue(cache.complete(cache.begin(),status("boot","first").put("copies",new JSONObject().put("next","cursor"))));
        ProjectSyncCache.Read previous=cache.begin();
        cache.showTargetsAfter("cursor");
        assertEquals("cursor",cache.targetCursor());
        assertFalse(cache.status("project").has("copies"));
        assertFalse(cache.complete(previous,status("boot","stale")));
        assertTrue(cache.complete(cache.begin(),status("boot","first").put("copies",new JSONObject())));
        cache.select("other","boot");
        assertEquals("",cache.targetCursor());
    }
}
