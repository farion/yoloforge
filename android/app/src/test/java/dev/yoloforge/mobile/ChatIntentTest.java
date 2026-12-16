package dev.yoloforge.mobile;

import static org.junit.Assert.*;
import org.json.JSONObject;
import org.junit.Test;
import java.util.List;
import java.util.Set;

public final class ChatIntentTest {
    private JSONObject request(boolean enqueue)throws Exception{
        return new JSONObject().put("external",new JSONObject().put("kind","permission")
            .put("payload",new JSONObject().put("action","factory_direct_intent")
                .put("metadata",new JSONObject().put("direct_intent",new JSONObject()
                    .put("title","Suche").put("prompt","Nach Datum sortieren").put("enqueue",enqueue)))));
    }
    @Test public void confirmationShowsTheRequestedCreationActionWithoutClaimingSuccess()throws Exception{
        for(boolean enqueue:new boolean[]{false,true}){
            ChatIntent intent=ChatIntent.from(request(enqueue));
            assertEquals("Suche",intent.title());
            assertEquals("Nach Datum sortieren",intent.prompt());
            assertEquals(enqueue,intent.enqueue());
            assertEquals(enqueue?R.string.chat_intent_enqueue:R.string.chat_intent_save_draft,intent.action());
            assertTrue(intent.ticket().isEmpty());
        }
    }
    @Test public void onlyFactorySavedResultsOfferAReachableIntentOrDraft()throws Exception{
        for(boolean draft:new boolean[]{false,true}){
            JSONObject row=request(!draft);
            row.getJSONObject("external").getJSONObject("payload")
                .put("ticket_id","saved-intent").put("stage",draft?"draft":"queued");
            ChatIntent intent=ChatIntent.from(row);
            assertEquals("saved-intent",intent.ticket());
            assertEquals(draft,intent.draft());
            assertEquals(draft?R.string.chat_intent_draft_saved:R.string.chat_intent_saved,intent.savedLabel());
        }
        JSONObject proposal=request(false);
        proposal.getJSONObject("external").getJSONObject("payload").put("action","factory_direct_propose_finish");
        assertNull(ChatIntent.from(proposal));
        assertNull(ChatIntent.from(new JSONObject()));
    }
    @Test public void savedLinksUseFreshHeadersAndStayInTheirOwnChat()throws Exception{
        JSONObject stale=request(false).put("id","question").put("command_id","this-chat");
        JSONObject header=new JSONObject().put("id","question").put("command_id","this-chat")
            .put("external",new JSONObject().put("kind","permission").put("payload",new JSONObject()
                .put("_factory_metadata_only",true).put("ticket_id","saved-draft").put("stage","draft")));
        JSONObject unrelated=new JSONObject(header.toString()).put("id","other").put("command_id","other-chat");
        List<JSONObject> links=ChatIntent.savedResults(List.of(stale),List.of(header,unrelated),Set.of("this-chat"));
        assertEquals(1,links.size());
        assertEquals("saved-draft",ChatIntent.from(links.get(0)).ticket());
    }
}
