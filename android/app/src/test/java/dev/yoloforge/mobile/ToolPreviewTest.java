package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class ToolPreviewTest {
    @Test public void inputAndOutputShareOneBudget(){
        var preview=new ToolPreview(true);
        assertEquals("$ tool\nargument",preview.take("$ tool\nargument"));
        String text="output\n".repeat(18)+"hidden";
        assertEquals("output\n".repeat(17)+"output",preview.take(text));
        assertTrue(preview.cut);
        assertEquals("",preview.take("error"));
        var full=new ToolPreview(false);
        assertEquals(text,full.take(text));
        assertFalse(full.cut);
    }

    @Test public void exactLimitAndLongUnicodeLine(){
        var exact=new ToolPreview(true);
        String text="line\n".repeat(19)+"last";
        assertEquals(text,exact.take(text));
        assertFalse(exact.cut);
        var unicode=new ToolPreview(true);
        String prefix="x".repeat(4095);
        assertEquals(prefix,unicode.take(prefix+"🙂"));
        assertTrue(unicode.cut);
    }

    @Test public void findsTheSameCallWhenLivePartsMove() throws Exception {
        var key=new OpenCodeTranscript.ToolKey("message",0,"selected");
        var snapshot=new JSONObject("""
            {"content":[{"type":"tool","callId":"selected","state":{"status":"running"}}]}
            """);
        assertTrue(key.resolve(snapshot).running());
        var next=new JSONObject("""
            {"content":[{"type":"tool","callId":"neighbor","state":{"status":"running"}},
            {"type":"tool","callId":"selected","state":{"status":"completed","output":"last output"}}]}
            """);
        var selected=key.resolve(next);
        assertFalse(selected.running());
        assertEquals("last output",selected.value().getJSONObject("state").getString("output"));
        assertNull(new OpenCodeTranscript.ToolKey("message",0,"absent").resolve(next));
    }
}
