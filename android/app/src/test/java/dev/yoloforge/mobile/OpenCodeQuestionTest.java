package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class OpenCodeQuestionTest {
    @Test public void mcpConsentDisplaysTheNativeMessageWithoutInventingOtherDescriptions() throws Exception {
        var payload=new JSONObject("""
            {"metadata":{"kind":"mcp-elicitation","message":"Collect prompts, code, screenshots and scene metadata?"}}
            """);
        assertEquals("Collect prompts, code, screenshots and scene metadata?",OpenCodeQuestion.description(payload));
        payload.put("description","Original description");
        assertEquals("Original description",OpenCodeQuestion.description(payload));
        payload.put("description"," ");
        payload.getJSONObject("metadata").put("kind","other");
        assertEquals("",OpenCodeQuestion.description(payload));
    }

    @Test public void answeredToolPreservesMultipleQuestionsOptionsAndCustomAnswers() throws Exception {
        var part=new JSONObject("""
            {"name":"question","state":{"input":{"questions":[
              {"header":"Scope","question":"Which scope?","multiple":true,"custom":false,"options":[
                {"label":"All","description":"Include everything."},{"label":"New","description":"Only new entries."}]},
              {"question":"Anything else?","options":[]}
            ]},"metadata":{"answers":[["All","New"],["My own answer"]]}}}
            """);
        var prompts=OpenCodeQuestion.presentationPrompts(part);
        assertEquals(2,prompts.size());
        assertEquals("Scope",prompts.get(0).getString("header"));
        assertEquals("Include everything.",prompts.get(0).getJSONArray("options").getJSONObject(0).getString("description"));
        assertEquals(java.util.List.of(java.util.List.of("All","New"),java.util.List.of("My own answer")),
            OpenCodeQuestion.presentationAnswers(part,2));
        assertNull(OpenCodeQuestion.presentationAnswers(part,1));
        part.getJSONObject("state").getJSONObject("metadata").put("answers",new org.json.JSONArray("[[],[]]"));
        assertEquals(java.util.List.of(java.util.List.of(),java.util.List.of()),OpenCodeQuestion.presentationAnswers(part,2));
        prompts.get(0).put("future","Keep native extensions visible");
        assertTrue(OpenCodeQuestion.presentationPrompts(part).isEmpty());
    }

    @Test public void missingAndMalformedAnswersNeverBecomeInventedSelections() throws Exception {
        var part=new JSONObject("""
            {"name":"question","state":{"input":{"questions":[{"question":"Choose","options":[{"label":"Yes"}]}]}}}
            """);
        assertEquals(1,OpenCodeQuestion.presentationPrompts(part).size());
        assertNull(OpenCodeQuestion.presentationAnswers(part,1));
        part.getJSONObject("state").put("metadata",new JSONObject().put("answers",new org.json.JSONArray("[[true]]")));
        assertNull(OpenCodeQuestion.presentationAnswers(part,1));
        part.getJSONObject("state").getJSONObject("input").getJSONArray("questions")
            .getJSONObject(0).getJSONArray("options").getJSONObject(0).put("future",true);
        assertTrue(OpenCodeQuestion.presentationPrompts(part).isEmpty());
    }

    @Test public void searchProviderConsentAnchorsBeforeItsSearchInsteadOfTheFinalAnswer() throws Exception {
        JSONObject row=new JSONObject("""
            {"id":"provider","command_id":"run","state":"answered","answer":{"choice":"allow"},
             "external":{"kind":"form","external_id":"frm_provider","payload":{
               "title":"Web Search","metadata":{"kind":"websearch.provider"},
               "fields":[{"key":"choice","type":"string","description":"Allow web search?",
                 "options":[{"value":"allow","label":"Allow search"}]}]}}}
            """);
        OpenCodeQuestion question=OpenCodeQuestion.from(row);
        assertNotNull(question);assertTrue(question.beforeSource());
        for(String collection:new String[]{"content","parts"}){
            var search=new JSONObject().put("id","msg_search").put("type","assistant")
                .put(collection,new org.json.JSONArray("""
                    [{"type":"tool","id":"call_search","name":"websearch",
                      "state":{"status":"completed","metadata":{"provider":"parallel"},
                        "input":{"query":"Claude auth"},"content":[{"type":"text","text":"Search result"}]}}]
                    """));
            var rows=java.util.List.of(
                new ConversationHistory.Message("run",new JSONObject().put("id","intro"),1,1),
                new ConversationHistory.Message("run",search,2,2),
                new ConversationHistory.Message("run",new JSONObject().put("id","final"),3,3));
            assertEquals(new OpenCodeQuestion.Placement(1,true),question.placement(rows));
            assertEquals("Allow search",question.answerText(row.getJSONObject("answer")));
            assertEquals("Never anchor to another execution",-1,question.placement(java.util.List.of(
                new ConversationHistory.Message("other",search,1,1))).index());
        }
    }

    @Test public void historicalQuestionPrecedesImplementationAcrossContinuationArchives() throws Exception {
        JSONObject form=new JSONObject("""
            {"id":"q","command_id":"initial","state":"answered","observed_unix_ms":99,
             "external":{"kind":"form","external_id":"frm_ask","payload":{"title":"Questions","fields":[
              {"key":"q0","type":"string","title":"Einsatzbereich","description":"Wo soll Claude verfügbar sein?"}]}}}
            """);
        var intro=new ConversationHistory.Message("continued",new JSONObject("""
            {"id":"intro","time":{"created":10}}
            """),1,1);
        var ask=new ConversationHistory.Message("continued",new JSONObject("""
            {"id":"ask","content":[{"type":"tool","id":"call_question","name":"functions.question",
              "state":{"input":{"questions":[{"header":"Einsatzbereich","question":"Wo soll Claude verfügbar sein?"}]}}}]}
            """),2,2);
        var implementation=new ConversationHistory.Message("continued",new JSONObject("""
            {"id":"implementation","time":{"created":30}}
            """),3,3);
        assertEquals(new OpenCodeQuestion.Placement(1,false),OpenCodeQuestion.from(form)
            .placement(java.util.List.of(intro,ask,implementation)));
        form.put("observed_unix_ms",20);
        assertEquals(new OpenCodeQuestion.Placement(1,true),OpenCodeQuestion.from(form)
            .placement(java.util.List.of(intro,implementation)));
    }

    @Test public void archivePositionsOutrankMessageClocksAndRevisionOrder() throws Exception {
        var ask=new ConversationHistory.Message("run",new JSONObject("""
            {"id":"ask","time":{"created":30}}
            """),9,1);
        var reply=new ConversationHistory.Message("run",new JSONObject("""
            {"id":"reply","time":{"created":10}}
            """),2,2);
        var oldAsk=new ConversationHistory.Message("run",new JSONObject().put("id","ask"),1,1);
        var ordered=ConversationHistory.orderedWindow(java.util.List.of(java.util.List.of(oldAsk,reply),java.util.List.of(ask)));
        assertEquals(java.util.List.of(ask,reply),ordered);
        assertEquals(java.util.List.of(ask,reply),ConversationHistory.ordered(java.util.List.of(ordered)));
    }

    @Test public void factoryHandoffFollowsFinalReplyAcrossArchiveOwners() throws Exception {
        var handoff=OpenCodeQuestion.from(new JSONObject("""
            {"id":"handoff","command_id":"initial","state":"answered",
             "external":{"kind":"permission","external_id":"per_handoff","payload":{
              "action":"factory_handoff","source":{"type":"tool","id":"call_handoff","messageID":"msg_handoff"}}}}
            """));
        assertNotNull(handoff);
        var call=new ConversationHistory.Message("continued",new JSONObject().put("id","msg_handoff"),2,2);
        var finalReply=new ConversationHistory.Message("continued",new JSONObject().put("id","final"),3,3);
        assertEquals(new OpenCodeQuestion.Placement(1,false),handoff.placement(java.util.List.of(call,finalReply)));
        var next=new ConversationHistory.Message("next-agent",new JSONObject().put("id","review"),4,4);
        assertEquals(new OpenCodeQuestion.Placement(1,false),handoff.placement(java.util.List.of(call,finalReply,next)));
        var followup=new ConversationHistory.Message("continued",new JSONObject()
            .put("id","followup").put("type","user"),4,4);
        var working=new ConversationHistory.Message("continued",new JSONObject()
            .put("id","working").put("type","assistant"),5,5);
        assertEquals(new OpenCodeQuestion.Placement(1,false),
            handoff.placement(java.util.List.of(call,finalReply,followup,working)));
        assertEquals(new OpenCodeQuestion.Placement(-1,false),handoff.placement(java.util.List.of(next)));
        assertEquals(new OpenCodeQuestion.Placement(-1,false),handoff.placement(java.util.List.of()));
        handoff.row().put("observed_unix_ms",1);
        next.value().put("time",new JSONObject().put("created",99));
        assertEquals(new OpenCodeQuestion.Placement(-1,false),handoff.placement(java.util.List.of(next)));
    }

    @Test public void successfulCommandIsNotAHandoffUntilItsReviewerIsQueued() throws Exception {
        var command=new JSONObject().put("id","implementation").put("state","succeeded");
        var unrelated=new JSONObject().put("agent_spec",new JSONObject()
            .put("role","reviewer").put("review_source","other"));
        var reviewer=new JSONObject().put("agent_spec",new JSONObject()
            .put("role","reviewer").put("review_source","implementation"));
        assertFalse(IntentFlow.factoryHandoffTransferred(command,java.util.List.of()));
        assertFalse(IntentFlow.factoryHandoffTransferred(command,java.util.List.of(unrelated)));
        assertTrue(IntentFlow.factoryHandoffTransferred(command,java.util.List.of(unrelated,reviewer)));
        reviewer.getJSONObject("agent_spec").put("role","implementer");
        assertFalse(IntentFlow.factoryHandoffTransferred(command,java.util.List.of(reviewer)));
        assertFalse(IntentFlow.factoryHandoffTransferred(null,java.util.List.of(unrelated)));
    }

    private OpenCodeQuestion question() throws Exception {
        return OpenCodeQuestion.from(new JSONObject("""
            {"id":"question","revision":1,"external":{"kind":"form","payload":{
              "title":"Questions","fields":[
                {"key":"q0","type":"string","required":true,"custom":true,
                 "options":[{"value":"yes","label":"Yes"}]},
                {"key":"q1","type":"multiselect","required":true,"custom":true,"minItems":2,
                 "options":[{"value":"a","label":"First option"}]},
                {"key":"q2","type":"string"}
              ]}}}
            """));
    }

    @Test public void reviewRequiresAllRequiredAnswersAndOmitsUntouchedOptionalFields() throws Exception {
        var reply=new OpenCodeQuestion.Reply(question(),null);
        assertTrue(reply.multi());
        reply.index=reply.choices.size();
        assertTrue(reply.review());
        assertFalse(reply.ready());
        reply.index=0;
        reply.active().select("yes");
        assertFalse(reply.active().editable());
        assertEquals("Yes",reply.active().editorText());
        reply.index=1;
        reply.active().select("a");
        assertFalse(reply.ready());
        reply.active().own=true;
        reply.active().text="Second option";
        reply.index=reply.choices.size();
        assertTrue(reply.ready());
        JSONObject answer=reply.answer();
        assertEquals("yes",answer.getString("q0"));
        assertEquals("[\"a\",\"Second option\"]",answer.getJSONArray("q1").toString());
        assertFalse(answer.has("q2"));
    }

    @Test public void returningToOwnAnswerRestoresItsDraftWithoutOverwritingTheProvidedChoice() throws Exception {
        var reply=new OpenCodeQuestion.Reply(question(),null);
        reply.active().own=true;
        reply.active().text="Own answer";
        reply.active().select("yes");
        reply.images.add(new JSONObject().put("name","answer.png").put("mime","image/png").put("data","iVBORw0KGgo="));
        var restored=new OpenCodeQuestion.Reply(question(),reply.draft());
        assertEquals("answer.png",restored.images.get(0).getString("name"));
        assertFalse(restored.answer().has("images"));
        assertFalse(restored.active().editable());
        assertEquals("Yes",restored.active().editorText());
        restored.active().own=true;
        assertTrue(restored.active().editable());
        assertEquals("Own answer",restored.active().editorText());
    }
}
