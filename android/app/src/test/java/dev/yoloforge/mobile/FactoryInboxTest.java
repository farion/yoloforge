package dev.yoloforge.mobile;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class FactoryInboxTest {
    private final FactoryInbox.Query query=new FactoryInbox.Query("project",true,"search",20);

    @Test public void totalsAreDecodedEvenOnAnEmptyPage() throws Exception {
        var page=FactoryInbox.Page.decode(query,new JSONObject("{\"entries\":[],\"counts\":{\"open\":151,\"archive\":0}}"));
        assertTrue(page.entries().isEmpty());
        assertEquals(new FactoryInbox.TabCounts(151,0),page.counts());
    }

    @Test public void oldServerPageHasNoTotalsRatherThanZeroes() throws Exception {
        assertNull(FactoryInbox.Page.decode(query,new JSONObject("{\"entries\":[]}")).counts());
    }

    @Test(expected=JSONException.class) public void negativeTotalsAreRejected() throws Exception {
        FactoryInbox.Page.decode(query,new JSONObject("{\"entries\":[],\"counts\":{\"open\":-1,\"archive\":0}}"));
    }

    @Test public void countsShareScopeAcrossTabsAndPagesOnly() {
        assertTrue(query.sameFilters(new FactoryInbox.Query("project",false,"search",0)));
        assertFalse(query.sameFilters(new FactoryInbox.Query(null,true,"search",20)));
        assertFalse(query.sameFilters(new FactoryInbox.Query("project",true,"new search",20)));
    }
}
