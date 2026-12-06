package dev.yoloforge.mobile;

import java.util.List;
import java.util.Set;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class ConversationQuestionsTest {
    private static final String DETAILS="POST /v1/questions/details";

    @Test public void cachedFormWithoutHeaderStaysInItsSessionAndRefreshesDelivery() throws Exception {
        try(var factory=new DelayedFactory()){
            var client=new Api(factory.endpoint(),"test-key");
            var questions=new ConversationQuestions();
            var sources=Set.of("run");
            factory.reply(DETAILS,200,detail("chosen","run",1,"pending"));

            var open=questions.read(client,List.of(),sources,"chosen",true);
            assertEquals(1,open.size());
            assertTrue(MainActivity.questionOpen(open.get(0)));
            assertEquals("chosen",open.get(0).getString("id"));
            assertEquals("Antwort eingeben",open.get(0).getJSONObject("external").getJSONObject("payload")
                .getJSONArray("fields").getJSONObject(0).getString("title"));
            assertEquals(1,factory.count(DETAILS));
            var cached=questions.read(client,List.of(),sources,null,false);
            assertEquals(1,cached.size());
            assertEquals("chosen",cached.get(0).getString("id"));
            assertTrue(MainActivity.questionOpen(cached.get(0)));
            assertTrue(questions.read(client,List.of(),Set.of("foreign-run"),null,true).isEmpty());
            assertEquals(1,factory.count(DETAILS));

            factory.reply(DETAILS,200,detail("chosen","run",2,"answer_queued"));
            assertEquals("answer_queued",questions.read(client,List.of(),sources,null,true).get(0).getString("state"));
            factory.reply(DETAILS,200,detail("chosen","run",3,"answered"));
            JSONObject answered=questions.read(client,List.of(),sources,null,true).get(0);
            assertEquals("answered",answered.getString("state"));
            assertEquals(3L,answered.getLong("revision"));
            assertEquals(3,factory.count(DETAILS));
        }
    }

    @Test public void missingHeaderDoesNotAllowUnrequestedQuestionDetails() throws Exception {
        try(var factory=new DelayedFactory()){
            var client=new Api(factory.endpoint(),"test-key");
            var questions=new ConversationQuestions();
            factory.reply(DETAILS,200,detail("other","run",1,"pending"));

            assertThrows(JSONException.class,()->questions.read(client,List.of(),Set.of("run"),"chosen",true));
        }
    }

    private static String detail(String id,String run,int revision,String state){
        return """
            [{"id":"%s","command_id":"%s","revision":%d,"state":"%s",
              "external":{"kind":"form","payload":{"fields":[{"title":"Antwort eingeben"}]}}}]
            """.formatted(id,run,revision,state);
    }
}
