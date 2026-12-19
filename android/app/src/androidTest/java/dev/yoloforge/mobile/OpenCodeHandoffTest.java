package dev.yoloforge.mobile;

import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import java.util.HashSet;

import static org.junit.Assert.*;

public final class OpenCodeHandoffTest {
    @Test public void showsStatusAndNoteWithoutInternalDetails() throws Exception {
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
            assertEquals(2,block.getChildCount());
            var status=(TextView)block.getChildAt(0);
            assertEquals(context.getString(R.string.open_code_handoff_requested),status.getText().toString());
            assertEquals(FactoryStyle.PETROL,status.getCurrentTextColor());
            assertEquals(FactoryStyle.FACTORY_BACKGROUND,((android.graphics.drawable.ColorDrawable)block.getBackground()).getColor());
            assertEquals("Runner sichert den Review-Snapshot.",((TextView)block.getChildAt(1)).getText().toString());
            assertTrue(expanded.isEmpty());

            transcript.removeAllViews();
            var command=new JSONObject();
            try{
                command.put("state","succeeded");
                command.put("agent_spec",new JSONObject().put("role","implementer"));
            }catch(org.json.JSONException e){throw new AssertionError(e);}
            new OpenCodeTranscript(transcript,null,expanded).factoryControl("handoff",question,command,true);
            block=(LinearLayout)transcript.getChildAt(0);
            assertEquals(1,block.getChildCount());
            assertTrue(((TextView)block.getChildAt(0)).getText().toString().contains("Reviewer"));
        });
    }
}
