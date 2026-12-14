package dev.yoloforge.mobile;

import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import java.util.HashSet;

import static org.junit.Assert.*;

public final class OpenCodeHandoffTest {
    @Test public void showsStatusAndNoteWithCollapsibleStructuredDetails() throws Exception {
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
            var expanded=new HashSet<String>();
            new OpenCodeTranscript(transcript,null,expanded).factoryControl("handoff",question);

            var block=(LinearLayout)transcript.getChildAt(0);
            assertEquals(3,block.getChildCount());
            var status=(TextView)block.getChildAt(0);
            assertEquals(context.getString(R.string.open_code_handoff_requested),status.getText().toString());
            assertEquals(FactoryStyle.PURPLE,status.getCurrentTextColor());
            assertEquals(FactoryStyle.FACTORY_BACKGROUND,((android.graphics.drawable.ColorDrawable)block.getBackground()).getColor());
            assertEquals("Runner sichert den Review-Snapshot.",((TextView)block.getChildAt(1)).getText().toString());
            var disclosure=(LinearLayout)block.getChildAt(2);
            var toggle=(Button)disclosure.getChildAt(0);
            var body=(LinearLayout)disclosure.getChildAt(1);
            assertEquals(context.getString(R.string.open_code_details),toggle.getText().toString());
            assertEquals(View.GONE,body.getVisibility());
            assertEquals(0,body.getChildCount());
            assertTrue(toggle.performClick());
            assertEquals(View.VISIBLE,body.getVisibility());
            String details=((TextView)body.getChildAt(0)).getText().toString();
            assertTrue(details.contains("action: factory_handoff"));
            assertTrue(details.contains("source:\n    id: call_native"));
            assertTrue(details.contains("resources:\n    1: call_native"));
            assertTrue(details.contains("decision: once"));
            assertFalse(details.contains("\"action\":"));

            transcript.removeAllViews();
            new OpenCodeTranscript(transcript,null,expanded).factoryControl("handoff",question);
            block=(LinearLayout)transcript.getChildAt(0);
            disclosure=(LinearLayout)block.getChildAt(2);
            body=(LinearLayout)disclosure.getChildAt(1);
            assertEquals(View.VISIBLE,body.getVisibility());
            assertTrue(disclosure.getChildAt(0).performClick());
            assertEquals(View.GONE,body.getVisibility());
            assertTrue(expanded.isEmpty());
            assertEquals(View.VISIBLE,block.getChildAt(0).getVisibility());
            assertEquals(View.VISIBLE,block.getChildAt(1).getVisibility());
        });
    }
}
