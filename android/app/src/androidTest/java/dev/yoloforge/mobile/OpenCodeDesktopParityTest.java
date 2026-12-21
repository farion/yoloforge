package dev.yoloforge.mobile;

import android.text.Spanned;
import android.text.style.ImageSpan;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

/** Native geometry/interaction checks for the desktop transcript contract. */
public final class OpenCodeDesktopParityTest {
    @Test public void factoryPromptsAndHandoffsUsePetrolOnOppositeEdges() throws Exception {
        var question=json("""
            {"id":"handoff","state":"answered","answer":{"decision":"once"},
             "orchestration_note":"Runner secures snapshot",
             "external":{"kind":"permission","payload":{"action":"factory_handoff"}}}
            """);
        var command=json("""
            {"state":"accepted","agent_spec":{"role":"implementer"}}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var rows=new LinearLayout(context);rows.setOrientation(LinearLayout.VERTICAL);
            var transcript=new OpenCodeTranscript(rows);
            transcript.factoryControl("handoff",question,command);
            var handoff=(TranscriptHandoffView)rows.getChildAt(rows.getChildCount()-1);
            assertEquals(context.getString(R.string.open_code_handoff_preparing,"Reviewer"),
                handoff.textBlocks().get(0));
            assertEquals(FactoryStyle.PETROL,handoff.previewLines().get(0).color());
            assertNotEquals(FactoryStyle.PURPLE,FactoryStyle.PETROL);
            var block=new LinearLayout(context);
            for(boolean right:new boolean[]{false,true}){
                if(right)FactoryStyle.markFactoryHandoff(block);else FactoryStyle.markFactoryOrder(block);
                var bitmap=android.graphics.Bitmap.createBitmap(200,40,android.graphics.Bitmap.Config.ARGB_8888);
                block.getBackground().setBounds(0,0,200,40);
                block.getBackground().draw(new android.graphics.Canvas(bitmap));
                assertEquals(FactoryStyle.PETROL,bitmap.getPixel(right?199:0,20));
                assertEquals(FactoryStyle.FACTORY_BACKGROUND,bitmap.getPixel(right?0:199,20));
            }
            try{command.put("state","succeeded");}catch(org.json.JSONException e){throw new AssertionError(e);}
            assertEquals(context.getString(R.string.open_code_handoff_to,"Reviewer"),
                IntentFlow.factoryHandoffReceipt(context,question,command,true));
        });
    }

    @Test public void outcomesUseFooterIconsAndUnknownEventsRemainVisible() throws Exception {
        var reply=new JSONObject("""
            {"id":"reply","type":"assistant","text":"Original answer",
             "model":{"id":"native-model"},"time":{"created":1000,"completed":2000}}
            """);
        for(String outcome:new String[]{"succeeded","failed","interrupted"}){
            var marker=new JSONObject().put("id","end").put("type","idle").put("outcome",outcome)
                .put("time",new JSONObject().put("created",2001));
            var instrumentation=InstrumentationRegistry.getInstrumentation();
            instrumentation.runOnMainSync(()->{
                var rows=new LinearLayout(instrumentation.getTargetContext());
                rows.setOrientation(LinearLayout.VERTICAL);
                var transcript=new OpenCodeTranscript(rows);
                transcript.append(reply);
                int before=rows.getChildCount();
                transcript.append(marker);
                assertEquals("No second status message",before,rows.getChildCount());
                var footer=(TranscriptFooterView)rows.getChildAt(before-1);
                assertTrue(footer.state().text().startsWith("native-model"));
                assertEquals(1,spansInLastRow(rows));
                assertTrue(footer.state().description(id->instrumentation.getTargetContext().getString(id))
                    .contains(instrumentation.getTargetContext().getString(switch(outcome){
                        case "succeeded" -> R.string.open_code_turn_completed;
                        case "failed" -> R.string.open_code_turn_failed;
                        default -> R.string.open_code_turn_interrupted;
                    })));
                transcript.append(json("""
                    {"type":"factory_publication","publication":{"outcome":"local"}}
                    """));
                assertEquals("Publication still belongs to the answer footer",before,rows.getChildCount());
                assertTrue(footer.state().text().contains("Änderungen übernommen"));
                // A user prompt starts a new turn; never attach to an older answer.
                transcript.append(json("{\"id\":\"next\",\"type\":\"user\",\"text\":\"Next\"}"));
                transcript.append(marker);
                assertEquals(1,spansInLastRow(rows));
                transcript.append(json("""
                    {"id":"future","type":"idle","outcome":"succeeded","time":{"created":2002},"future":"Preserve me"}
                    """));
                assertTrue(((TranscriptPanelView)rows.getChildAt(rows.getChildCount()-1)).textBlocks().get(0).contains("Preserve me"));
            });
        }
    }

    @Test public void failedTurnRetainsItsReadableErrorDetails() throws Exception {
        var marker=json("""
            {"id":"failure","type":"idle","outcome":"failed","time":{"created":2001},
             "error":{"message":"Original failure message","status":503}}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var rows=new LinearLayout(instrumentation.getTargetContext());rows.setOrientation(LinearLayout.VERTICAL);
            new OpenCodeTranscript(rows).append(marker);
            var footer=(TranscriptFooterView)rows.getChildAt(0);
            var preview=(Spanned)footer.previewText();
            assertEquals(1,preview.getSpans(0,preview.length(),ImageSpan.class).length);
            var error=(TranscriptNoticeView)rows.getChildAt(rows.getChildCount()-1);
            assertTrue(error.textBlocks().contains("Original failure message"));
        });
    }

    @Test public void activityDisclosuresArePlainCliLinesAndToolsUseFullWidth() throws Exception {
        var shell=json("{\"id\":\"shell\",\"type\":\"shell\",\"command\":\"check\",\"output\":{\"output\":\"Original output\"}}");
        var tool=json("""
            {"id":"tool-step","type":"assistant","parts":[
              {"id":"read","type":"tool","name":"read","state":{"status":"completed","input":{"path":"file.txt"},"output":"Contents"}}]}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var rows=new LinearLayout(context);rows.setOrientation(LinearLayout.VERTICAL);
            var transcript=new OpenCodeTranscript(rows);
            transcript.append(shell);transcript.append(tool);transcript.finish(false);
            var group=(TranscriptDisclosure)rows.getChildAt(0);
            var toggle=(TranscriptDisclosureView)group.getChildAt(0);
            assertNull("No card, button fill or hover fill",toggle.getBackground());
            assertEquals(0,toggle.getMinimumHeight());
            assertEquals(0,toggle.getPaddingTop());assertEquals(0,toggle.getPaddingBottom());
            assertEquals(context.getResources().getQuantityString(R.plurals.open_code_commands,1,1)+", "+
                context.getResources().getQuantityString(R.plurals.open_code_tools,1,1),group.state().getCaption().getText());
            group.toggle();
            var details=(LinearLayout)group.getChildAt(1);
            assertEquals(View.VISIBLE,details.getVisibility());
            assertEquals(2,details.getChildCount());
            for(int i=0;i<2;i++){
                var block=details.getChildAt(i);
                assertTrue(block instanceof ToolCardView);
                assertEquals(-1,block.getLayoutParams().width);
            }
            group.toggle();
            assertEquals(View.GONE,details.getVisibility());
        });
    }

    private static int spansInLastRow(LinearLayout rows){
        var text=((TranscriptFooterView)rows.getChildAt(rows.getChildCount()-1)).previewText();
        return ((Spanned)text).getSpans(0,text.length(),ImageSpan.class).length;
    }
    private static JSONObject json(String text){
        try{return new JSONObject(text);}catch(org.json.JSONException error){throw new AssertionError(error);}
    }
}
