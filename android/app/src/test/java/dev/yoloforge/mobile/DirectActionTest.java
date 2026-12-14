package dev.yoloforge.mobile;

import static org.junit.Assert.*;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class DirectActionTest {
    private static final String INTENT="[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    private static final String RELEASE="[Release anlegen](yoloforge://direct/release)";

    @Test public void opensOnlyTheExactTerminalActionAndKeepsTheBrief(){
        String brief="Suche verbessern\n\nErgebnisliste nach Datum sortieren.";
        DirectAction intent=DirectAction.parse(brief+"\n\n"+INTENT);
        assertEquals(DirectAction.Kind.FOLLOW_UP,intent.kind());
        assertEquals(brief,intent.brief());
        assertEquals(brief,DirectAction.visible(intent.source(),intent));
        assertEquals(DirectAction.Kind.RELEASE,DirectAction.parse("Bereit.\r\n\r\n"+RELEASE).kind());
        assertNull(DirectAction.parse("```md\n"+brief+"\n\n"+INTENT));
        assertNull(DirectAction.parse(brief+"\n"+INTENT));
        assertNull(DirectAction.parse(brief+"\n\n"+INTENT+"\nWeiterer Text"));
        assertNull(DirectAction.parse(brief+"\n\n"+INTENT.replace("/follow-up","/follow-up?project=other")));
    }

    @Test public void onlyCompletedAssistantRepliesOfferActions() throws Exception {
        JSONObject message=new JSONObject().put("type","assistant").put("content",new JSONArray()
            .put(new JSONObject().put("type","text").put("text","Bereit.\n\n"+RELEASE)));
        assertNull(DirectAction.fromMessage(message));
        assertNull(DirectAction.fromMessage(message.put("finish","tool-calls")));
        assertEquals(DirectAction.Kind.RELEASE,DirectAction.fromMessage(message.put("finish","stop")).kind());
        assertNull(DirectAction.fromMessage(message.put("type","user")));
    }
}
