package dev.yoloforge.mobile;

import android.text.Spanned;
import android.text.style.StyleSpan;
import android.widget.LinearLayout;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OverviewPreviewTest {
    @Test public void showsRunningToolsInTheCollapsedGroupAndPreviewButNotAfterCompletion() throws Exception {
        JSONObject reply=new JSONObject("""
            {"type":"assistant","parts":[{"type":"tool","name":"bash",
                "state":{"status":"running","input":{"command":"bash .factory/validate.sh"}}}]}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var transcript=new LinearLayout(instrumentation.getTargetContext());
            var renderer=new OpenCodeTranscript(transcript);
            renderer.append(reply,"reply");renderer.finish();
            var group=(LinearLayout)transcript.getChildAt(0);
            var toggle=(android.widget.Button)group.getChildAt(0);
            assertTrue(OpenCodeRowActivity.active(toggle));
            assertTrue(OpenCodeTranscript.previewLines(transcript).get(0).active());
            toggle.performClick();
            var details=(LinearLayout)group.getChildAt(1);
            var tool=(LinearLayout)details.getChildAt(0);
            assertTrue(OpenCodeRowActivity.active((android.widget.TextView)tool.getChildAt(1)));
        });
        reply.getJSONArray("parts").getJSONObject(0).getJSONObject("state").put("status","completed");
        instrumentation.runOnMainSync(()->{
            var transcript=new LinearLayout(instrumentation.getTargetContext());
            var renderer=new OpenCodeTranscript(transcript);
            renderer.append(reply,"reply");renderer.finish();
            assertFalse(OpenCodeTranscript.previewLines(transcript).get(0).active());
        });
    }

    @Test public void takesOnlyVisibleRenderedLinesAndKeepsFormatting() throws Exception {
        JSONObject prompt=new JSONObject().put("type","user").put("text","Older prompt");
        JSONObject reply=new JSONObject("""
            {"type":"assistant","parts":[
                {"type":"tool","name":"shell","state":{"output":"Hidden tool output"}},
                {"type":"text","text":"**Rendered emphasis**\\n\\nLast line"}]}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var transcript=new LinearLayout(instrumentation.getTargetContext());
            var renderer=new OpenCodeTranscript(transcript);
            renderer.append(prompt,"prompt");
            renderer.append(reply,"reply");
            renderer.finish();

            var lines=OpenCodeTranscript.previewLines(transcript);
            assertEquals(3,lines.size());
            assertEquals("1 Befehl",lines.get(0).text().toString());
            assertEquals("Rendered emphasis",lines.get(1).text().toString());
            assertEquals("Last line",lines.get(2).text().toString());
            assertEquals(1,((Spanned)lines.get(1).text()).getSpans(0,17,StyleSpan.class).length);
        });
    }
}
