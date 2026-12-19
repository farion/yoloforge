package dev.yoloforge.mobile;

import static org.junit.Assert.*;

import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class OpenCodeTranscriptTest {
    @Test public void executionCompletionStopsActivityWithoutNativeHistoryMarkers() throws Exception {
        assertFalse(OpenCodeTranscript.executionFinished(null));
        for(String state:new String[]{"pending","accepted","succeeded","failed"}){
            for(String phase:new String[]{"starting","running","waiting_input","finalizing","succeeded","failed","interrupted"}){
                JSONObject command=new JSONObject().put("state",state)
                    .put("agent_progress",new JSONObject().put("phase",phase));
                boolean ended=java.util.List.of("succeeded","failed").contains(state)
                    ||java.util.List.of("succeeded","failed","interrupted").contains(phase);
                assertEquals(state+"/"+phase,ended,OpenCodeTranscript.executionFinished(command));
                var turn=new OpenCodeTranscript.ActivityTurn();
                if(OpenCodeTranscript.executionFinished(command))turn.complete();
                var nativeTool=new JSONObject("{\"type\":\"tool\",\"state\":{\"status\":\"running\"}}");
                var activity=new OpenCodeTranscript.Activity("tool",nativeTool,"",null,"partial",null,turn);
                assertEquals(!ended,activity.running());
                assertEquals("running",nativeTool.getJSONObject("state").getString("status"));
            }
        }
    }

    @Test public void sharedTurnOutcomesMatchDesktopWithoutLosingUnknownContent() throws Exception {
        try(var stream=getClass().getResourceAsStream("/opencode-turn-outcomes.json")){
            assertNotNull("Shared desktop/Android fixtures",stream);
            var cases=new JSONArray(new String(stream.readAllBytes(),java.nio.charset.StandardCharsets.UTF_8));
            for(int i=0;i<cases.length();i++){
                var test=cases.getJSONObject(i);
                assertEquals(test.getString("name"),test.isNull("outcome")?null:test.getString("outcome"),
                    OpenCodeTranscript.turnOutcome(test.getJSONObject("value")));
            }
        }
    }

    @Test public void activityAnimationBelongsToOneTurn() throws Exception {
        var turn=new OpenCodeTranscript.ActivityTurn();
        var tool=new JSONObject().put("type","tool").put("state",new JSONObject().put("status","running"));
        var first=new OpenCodeTranscript.Activity("tool",tool,"",null,"first",null,turn);
        var second=new OpenCodeTranscript.Activity("tool",tool,"",null,"second",null,turn);
        int[] updates={0};
        turn.onComplete(()->{
            assertFalse(first.running());
            assertFalse(second.running());
            updates[0]++;
        });
        assertTrue(first.running());
        assertTrue(second.running());
        turn.complete();
        turn.complete();
        assertEquals(1,updates[0]);
        var next=new OpenCodeTranscript.ActivityTurn();
        var live=new OpenCodeTranscript.Activity("tool",tool,"",null,"next",null,next);
        assertTrue(live.running());
        assertFalse(first.running());
        assertEquals("running",tool.getJSONObject("state").getString("status"));
        next.complete();
        assertFalse(live.running());
    }

    @Test public void activityTurnCompletionMatchesDesktopMarkersAndFinalSteps() throws Exception {
        assertTrue(OpenCodeTranscript.activityTurnComplete(new JSONObject(
            "{\"type\":\"assistant\",\"text\":\"Done\",\"time\":{\"created\":1,\"completed\":2}}")));
        for(String outcome:new String[]{"succeeded","failed","interrupted"}){
            var marker=new JSONObject().put("type","idle").put("outcome",outcome);
            assertTrue(OpenCodeTranscript.activityTurnComplete(marker));
            assertTrue(OpenCodeTranscript.activityTurnComplete(new JSONObject()
                .put("type","assistant").put("_factory_turn_marker",marker)));
        }
        for(String finish:new String[]{"stop","length","content-filter","error"}){
            var message=new JSONObject().put("type","assistant").put("finish",finish);
            assertFalse(OpenCodeTranscript.activityTurnComplete(message));
            assertTrue(OpenCodeTranscript.activityTurnComplete(message.put("time",new JSONObject().put("completed",2))));
        }
        for(String message:new String[]{
            "{\"type\":\"assistant\",\"finish\":\"tool-calls\",\"time\":{\"completed\":2}}",
            "{\"type\":\"assistant\",\"time\":{\"completed\":2}}",
            "{\"type\":\"assistant\",\"retry\":{\"attempt\":1}}",
            "{\"type\":\"idle\",\"outcome\":\"future\"}",
            "{\"type\":\"user\",\"finish\":\"stop\",\"time\":{\"completed\":2}}"
        })assertFalse(message,OpenCodeTranscript.activityTurnComplete(new JSONObject(message)));
    }

    private static final Map<Integer,String> TOOL_LABELS=Map.of(
        R.string.open_code_tool_unnamed,"Tool-Aufruf ohne Namen",
        R.string.open_code_tool_writing_command,"Befehl wird geschrieben …",
        R.string.open_code_tool_writing_input,"Eingabe wird geschrieben …",
        R.string.open_code_tool_missing_command,"läuft – kein Befehl übermittelt",
        R.string.open_code_tool_running,"läuft",
        R.string.open_code_tool_completed,"abgeschlossen"
    );

    @Test public void shellHeadingUsesOnlyTheReportedCommandAndStatus() throws Exception {
        for(String alias:new String[]{"shell","bash"}){
            var state=new JSONObject().put("status","streaming").put("input","{\"command\":\"cargo");
            var part=new JSONObject().put("type","tool").put("id","call").put("name",alias).put("state",state);
            var heading=OpenCodeTranscript.toolHeading(part,state.get("input"),TOOL_LABELS::get);
            assertEquals("$ Shell · Befehl wird geschrieben …",heading.text());
            assertTrue(heading.showRawInput());

            var input=new JSONObject().put("description","Check build").put("command","cargo check");
            state.put("status","running").put("input",input);
            heading=OpenCodeTranscript.toolHeading(part,input,TOOL_LABELS::get);
            assertEquals("$ Shell · cargo check · läuft",heading.text());
            assertEquals("command",heading.argumentKey());

            input.remove("command");
            heading=OpenCodeTranscript.toolHeading(part,input,TOOL_LABELS::get);
            assertEquals("$ Shell · läuft – kein Befehl übermittelt",heading.text());
            assertEquals("",heading.argumentKey());
            assertNotEquals("$ · läuft",heading.text());
        }
    }

    @Test public void namelessToolHeadingPreservesReportedStatus() throws Exception {
        var state=new JSONObject().put("status","running");
        var part=new JSONObject().put("type","tool").put("name"," ").put("state",state);
        var input=new JSONObject().put("command","cargo check");
        assertEquals("$ Tool-Aufruf ohne Namen · läuft",OpenCodeTranscript.toolHeading(part,input,TOOL_LABELS::get).text());
        state.put("status","completed");
        assertEquals("$ Tool-Aufruf ohne Namen · abgeschlossen",OpenCodeTranscript.toolHeading(part,input,TOOL_LABELS::get).text());
        state.put("status","paused");
        assertEquals("$ Tool-Aufruf ohne Namen · paused",OpenCodeTranscript.toolHeading(part,input,TOOL_LABELS::get).text());
    }

    private static JSONObject nativeStep() throws Exception {
        return new JSONObject("""
            {"type":"assistant","id":"msg_empty","agent":"build",
             "model":{"id":"gpt-6.2-sol","providerID":"factory-provider","variant":"default"},
             "content":[{"type":"text","text":""}],"snapshot":{"start":"native-snapshot"},
             "time":{"created":1796825075004,"firstToken":1796825077531}}
            """);
    }

    @Test public void metadataOnlyAssistantStepUsesTheModelLabel() throws Exception {
        var message=nativeStep();
        assertEquals("gpt-6.2-sol",OpenCodeTranscript.emptyAssistantModel(message));
        assertEquals("gpt-6.2-sol",OpenCodeTranscript.emptyAssistantModel(message.put("content",new JSONArray())));
    }

    @Test public void outputAndUnknownFieldsDoNotUseTheEmptyLabel() throws Exception {
        for(String type:new String[]{"text","tool","reasoning"}){
            var message=nativeStep();
            message.getJSONArray("content").getJSONObject(0).put("type",type).put("text","actual output");
            assertNull(OpenCodeTranscript.emptyAssistantModel(message));
        }
        var message=nativeStep();
        message.getJSONArray("content").getJSONObject(0).put("extension","future payload");
        assertNull(OpenCodeTranscript.emptyAssistantModel(message));
        message=nativeStep();
        message.getJSONObject("model").put("extension","other data");
        assertNull(OpenCodeTranscript.emptyAssistantModel(message));
        assertNull(OpenCodeTranscript.emptyAssistantModel(nativeStep().put("error",new JSONObject())));
    }
}
