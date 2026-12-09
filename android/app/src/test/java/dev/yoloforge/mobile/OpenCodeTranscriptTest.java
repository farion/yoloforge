package dev.yoloforge.mobile;

import static org.junit.Assert.*;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public final class OpenCodeTranscriptTest {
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
