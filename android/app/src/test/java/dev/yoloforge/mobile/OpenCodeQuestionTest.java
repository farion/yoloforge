package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public class OpenCodeQuestionTest {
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
            assertEquals(1,question.anchor(rows));
            assertEquals("Allow search",question.answerText(row.getJSONObject("answer")));
            assertEquals("Never anchor to another execution",-1,question.anchor(java.util.List.of(
                new ConversationHistory.Message("other",search,1,1))));
        }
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
        var restored=new OpenCodeQuestion.Reply(question(),reply.draft());
        assertFalse(restored.active().editable());
        assertEquals("Yes",restored.active().editorText());
        restored.active().own=true;
        assertTrue(restored.active().editable());
        assertEquals("Own answer",restored.active().editorText());
    }
}
