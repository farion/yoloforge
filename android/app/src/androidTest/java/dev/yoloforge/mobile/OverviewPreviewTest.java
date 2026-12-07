package dev.yoloforge.mobile;

import android.text.Spanned;
import android.text.style.StyleSpan;
import android.widget.LinearLayout;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OverviewPreviewTest {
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
