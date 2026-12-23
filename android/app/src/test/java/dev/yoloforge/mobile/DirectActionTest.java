package dev.yoloforge.mobile;

import static org.junit.Assert.*;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class DirectActionTest {
    @Test public void followUpArchiveQuestionTargetsOnlyTheConfirmedSourceChat() {
        assertEquals("chat", DirectAction.followUpChat("/v1/directs/chat/finish/intent/none/without-changes"));
        assertEquals("other", DirectAction.followUpChat("/v1/directs/other/finish/intent/command/with-changes"));
        assertNull(DirectAction.followUpChat("/v1/tasks/submit"));
        assertNull(DirectAction.followUpChat("/v1/directs/chat/archive"));
        assertNull(DirectAction.followUpChat("/v1/directs/chat/finish/intent/none/without-changes/extra"));
    }

    private static final String INTENT="[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    private static final String RELEASE="[Release anlegen](yoloforge://direct/release)";

    @Test public void followUpOpeningDoesNotConsumeTheLinkAndDeliveryKeepsItsOwnIdentity() throws Exception {
        DirectAction action=DirectAction.parse("Auftrag\n\n"+INTENT);
        assertFalse(action.consumeOnOpen());
        JSONObject pending=new JSONObject().put("path","/v1/directs/chat/finish/intent/none/without-changes")
            .put("direct_action","direct-action/server/chat/message");
        JSONObject restored=new JSONObject(pending.toString());
        assertEquals("direct-action/server/chat/message",DirectAction.confirmedFollowUp(restored));
        assertEquals("",DirectAction.confirmedFollowUp(new JSONObject()));
        assertEquals("",DirectAction.confirmedFollowUp(new JSONObject(pending.toString()).put("path","/v1/tasks/submit")));
        assertEquals("",DirectAction.confirmedFollowUp(new JSONObject().put("path",pending.getString("path"))));
    }

    @Test public void unavailableActionsAreRemovedAndOnlyLatestReplyCanOfferOne() throws Exception {
        String text="Weiter.\n\n"+INTENT;
        JSONObject answer=new JSONObject().put("type","assistant").put("finish","stop").put("text",text);
        JSONObject user=new JSONObject().put("type","user").put("text","Weiter");
        JSONObject idle=new JSONObject().put("type","idle");
        assertEquals("Weiter.",DirectAction.visible(text,null));
        assertEquals(0,DirectAction.latestMessage(java.util.List.of(answer,idle)));
        assertEquals(-1,DirectAction.latestMessage(java.util.List.of(answer,user,idle)));
        assertEquals(-1,DirectAction.latestMessage(java.util.List.of(answer,new JSONObject()
            .put("type","assistant").put("text","Noch am Arbeiten"))));
        assertEquals(2,DirectAction.latestMessage(java.util.List.of(answer,user,answer,idle)));
    }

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

    @Test public void labelPaddingFromAndroidScreenshotStillOffersTheAction() throws Exception {
        String brief="Blockierten Chat automatisch freigeben\n\nBeendete Läufe blockieren keine weiteren Prompts.";
        for(String padding:new String[]{" ","  ","\t"}){
            String text=brief+"\n\n["
                +padding+"Folge-Intent erstellen"+padding+"](yoloforge://direct/follow-up)";
            JSONObject message=new JSONObject().put("type","assistant").put("finish","stop")
                .put("content",new JSONArray().put(new JSONObject().put("type","text").put("text",text)));
            DirectAction action=DirectAction.fromMessage(message);
            assertNotNull(action);
            assertEquals(DirectAction.Kind.FOLLOW_UP,action.kind());
            assertEquals(brief,action.brief());
            assertEquals(brief,DirectAction.visible(text,action));
            assertNull(DirectAction.fromMessage(message.put("finish","tool-calls")));
            assertNull(DirectAction.parse(text.replace("/follow-up","/follow-up?project=other")));
            assertNull(DirectAction.parse("```md\n"+text));
            assertNull(DirectAction.parse("> "+text.replace("\n","\n> ")));
            assertNull(DirectAction.parse(text+"\nWeiterer Text"));
        }
        assertEquals(DirectAction.Kind.RELEASE,
            DirectAction.parse("Bereit.\n\n[ Release anlegen ](yoloforge://direct/release)").kind());
        assertNull(DirectAction.parse(brief+"\n\n[ Release anlegen ](yoloforge://direct/follow-up)"));
    }
}
