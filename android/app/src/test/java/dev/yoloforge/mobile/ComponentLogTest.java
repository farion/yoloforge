package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import java.io.StringWriter;
import java.util.List;

import static org.junit.Assert.*;

public class ComponentLogTest {
    private static final String RUNNER="14617fb3-1479-47cd-8015-567d55ff4351";

    private static JSONObject event(long sequence,long time,boolean runner) throws JSONException {
        return new JSONObject().put("sequence",sequence).put("created_unix_ms",time)
                .put("aggregate_id","fixture-"+sequence).put("kind",runner?"command.updated":"command.created")
                .put("payload",new JSONObject().put("state","accepted").put("runner_id",RUNNER));
    }

    private static JSONObject page(long before,JSONObject... events) throws JSONException {
        JSONArray rows=new JSONArray();
        for(JSONObject event:events)rows.put(event);
        return new JSONObject().put("events",rows).put("next_before",before);
    }

    @Test public void paginationAndLiveUpdatesKeepChronologicalOrderAndAnchor() throws JSONException {
        ComponentLog log=new ComponentLog();
        assertEquals("/v1/events/history",log.latestPath());
        log.accept(page(4,event(4,100,false),event(5,100,true)),true);
        List<ComponentLog.Entry> initial=log.entries();
        assertEquals(5,initial.get(0).sequence());
        assertSame(initial,log.entries());
        assertFalse(log.accept(page(0,event(5,20,false)),false));
        assertSame(initial,log.entries());
        assertEquals(4,log.before());
        log.accept(page(0,event(3,120,true)),true); // older by cursor, newer by timestamp
        log.accept(page(0,event(6,130,false)),false);
        assertEquals(0,log.before());
        assertEquals("/v1/events?after=6",log.latestPath());
        List<ComponentLog.Entry> current=log.entries();
        assertEquals(4,current.size());
        assertEquals(2,ComponentLog.indexOf(current,initial.get(0)));
        assertEquals(5,initial.get(0).sequence());
    }

    @Test public void unrelatedUpdatesReuseFilteredRowsAndSources() throws JSONException {
        ComponentLog log=new ComponentLog();
        log.accept(page(0,event(1,1,true)),true);
        log.selected="runner:"+RUNNER;
        List<ComponentLog.Entry> selected=log.entries();
        List<ComponentLog.Source> sources=log.sources();
        log.gui("local diagnostic");
        log.accept(page(0,event(2,2,false)),false);
        assertSame(selected,log.entries());
        assertEquals(sources,log.sources());
        log.accept(page(0,event(3,3,true)),false);
        assertSame(log.sources(),log.sources());
        assertEquals(2,log.entries().size());
        log.selected=ComponentLog.ALL;
        List<ComponentLog.Entry> combined=log.entries();
        assertEquals("local diagnostic",combined.get(0).message());
        assertEquals(3,combined.get(1).sequence());
        assertEquals(1,combined.get(3).sequence());
        log.gui("new local diagnostic");
        assertEquals("new local diagnostic",log.entries().get(0).message());
        assertSame(combined.get(1),log.entries().get(2));
        assertEquals(2,ComponentLog.indexOf(log.entries(),combined.get(1)));
    }

    @Test public void changingSignInKeepsLocalNoticesButDropsPreviousFactoryHistory() throws JSONException {
        ComponentLog old=new ComponentLog();
        old.accept(page(4,event(4,100,true)),true);
        old.gui("Factory-Verbindung unterbrochen");
        ComponentLog log=new ComponentLog(old);
        log.gui("Verbindung zur Factory hergestellt.");
        assertEquals("/v1/events/history",log.latestPath());
        assertEquals(0,log.before());
        assertEquals(List.of("Verbindung zur Factory hergestellt.","Factory-Verbindung unterbrochen"),
                log.entries().stream().map(ComponentLog.Entry::message).toList());
        log.selected=ComponentLog.FACTORY;
        assertTrue(log.entries().isEmpty());
        assertFalse(log.sources().stream().anyMatch(source->source.key().startsWith("runner:")));
    }

    @Test public void exportsLoadedSelectionAndOnlyAllowsSafeCategoriesInAnonymizedMode() throws Exception {
        String secret="Projekt Ähre · 198.51.100.4 · 2001:db8::4 · a@example.test · /home/Ada · token=private";
        ComponentLog log=new ComponentLog();
        JSONObject command=event(2,2,true).put("aggregate_id",secret);
        command.getJSONObject("payload").put("kind",secret).put("agent_progress",new JSONObject().put("phase",secret));
        log.accept(page(0,event(1,1,false).put("kind","command.updated."+secret),command),true);
        log.observeRunners(new JSONObject().put("runners",new JSONArray().put(new JSONObject().put("id",RUNNER).put("name","Ada's Runner"))));
        log.gui("first line\n"+secret);
        ComponentLog.Export all=log.export(true);
        log.selected="runner:"+RUNNER;
        StringWriter selected=new StringWriter();
        log.export(true).writeTo(selected);
        assertEquals("[Runner]  command.accepted\n",selected.toString());
        StringWriter raw=new StringWriter();
        log.export(false).writeTo(raw);
        assertTrue(raw.toString().contains("[Runner · Ada's Runner]  Auftrag angenommen · "+secret));
        assertFalse(raw.toString().contains("first line"));
        log.selected=ComponentLog.ALL;
        StringWriter allRaw=new StringWriter();
        log.export(false).writeTo(allRaw);
        assertTrue(allRaw.toString().contains("[GUI]  first line\n"+secret));
        StringWriter anonymous=new StringWriter();
        all.writeTo(anonymous);
        assertEquals("[GUI]  log.message\n[Runner]  command.accepted\n[Factory]  factory.event\n",anonymous.toString());
    }
}
