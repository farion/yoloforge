package dev.yoloforge.mobile;

import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeHandoffTest {
    @Test public void showsStatusNoteAndStructuredDetailsWithoutOpeningAnything() throws Exception {
        var question=new JSONObject("""
            {"state":"answered","orchestration_note":"Runner sichert den Review-Snapshot.",
             "external":{"kind":"permission","payload":{"action":"factory_handoff",
               "resources":["call_native"],"source":{"id":"call_native","type":"tool"}}},
             "answer":{"decision":"once"}}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var transcript=new LinearLayout(context);
            new OpenCodeTranscript(transcript).factoryControl("handoff",question);

            var block=(LinearLayout)transcript.getChildAt(0);
            assertEquals(3,block.getChildCount());
            var status=(TextView)block.getChildAt(0);
            assertEquals(context.getString(R.string.open_code_handoff_requested),status.getText().toString());
            assertEquals("Runner sichert den Review-Snapshot.",((TextView)block.getChildAt(1)).getText().toString());
            String details=((TextView)block.getChildAt(2)).getText().toString();
            assertTrue(details.contains("action: factory_handoff"));
            assertTrue(details.contains("source:\n    id: call_native"));
            assertTrue(details.contains("resources:\n    1: call_native"));
            assertTrue(details.contains("decision: once"));
            assertFalse(details.contains("\"action\":"));
        });
    }
}
