package dev.yoloforge.mobile;

import static org.junit.Assert.*;

import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class OpenCodeTranscriptTest {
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
