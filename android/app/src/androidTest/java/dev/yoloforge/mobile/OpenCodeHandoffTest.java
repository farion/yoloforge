package dev.yoloforge.mobile;

import android.widget.LinearLayout;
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

            var block=(TranscriptHandoffView)transcript.getChildAt(0);
            assertEquals(2,block.textBlocks().size());
            assertEquals(context.getString(R.string.open_code_handoff_requested),block.textBlocks().get(0));
            assertEquals(FactoryStyle.PETROL,block.previewLines().get(0).color());
            assertEquals("Runner sichert den Review-Snapshot.",block.textBlocks().get(1));
            assertTrue(expanded.isEmpty());

            transcript.removeAllViews();
            var command=new JSONObject();
            try{
                command.put("state","succeeded");
                command.put("agent_spec",new JSONObject().put("role","implementer"));
            }catch(org.json.JSONException e){throw new AssertionError(e);}
            new OpenCodeTranscript(transcript,null,expanded).factoryControl("handoff",question,command,true);
            block=(TranscriptHandoffView)transcript.getChildAt(0);
            assertEquals(1,block.textBlocks().size());
            assertTrue(block.textBlocks().get(0).contains("Reviewer"));
        });
    }
}
