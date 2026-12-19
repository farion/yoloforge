package dev.yoloforge.mobile;

import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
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
            var block=(LinearLayout)rows.getChildAt(rows.getChildCount()-1);
            assertEquals(context.getString(R.string.open_code_handoff_preparing,"Reviewer"),
                ((TextView)block.getChildAt(0)).getText().toString());
            assertEquals(FactoryStyle.PETROL,((TextView)block.getChildAt(0)).getCurrentTextColor());
            assertNotEquals(FactoryStyle.PURPLE,FactoryStyle.PETROL);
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
                var footer=(TextView)rows.getChildAt(before-1);
                assertTrue(footer.getText().toString().startsWith("native-model"));
                assertEquals(1,((Spanned)footer.getText()).getSpans(0,footer.length(),ImageSpan.class).length);
                assertNotNull(footer.getContentDescription());
                transcript.append(json("""
                    {"type":"factory_publication","publication":{"outcome":"local"}}
                    """));
                assertEquals("Publication still belongs to the answer footer",before,rows.getChildCount());
                assertTrue(footer.getText().toString().contains("Änderungen übernommen"));
                // A user prompt starts a new turn; never attach to an older answer.
                transcript.append(json("{\"id\":\"next\",\"type\":\"user\",\"text\":\"Next\"}"));
                transcript.append(marker);
                assertEquals(1,spansInLastRow(rows));
                transcript.append(json("""
                    {"id":"future","type":"idle","outcome":"succeeded","time":{"created":2002},"future":"Preserve me"}
                    """));
                assertTrue(((TextView)rows.getChildAt(rows.getChildCount()-1)).getText().toString().contains("Preserve me"));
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
            assertEquals(1,((Spanned)((TextView)rows.getChildAt(0)).getText())
                .getSpans(0,((TextView)rows.getChildAt(0)).length(),ImageSpan.class).length);
            var error=(LinearLayout)rows.getChildAt(rows.getChildCount()-1);
            assertEquals("Original failure message",((TextView)error.getChildAt(1)).getText().toString());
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
            var group=(LinearLayout)rows.getChildAt(0);
            var toggle=(TextView)group.getChildAt(0);
            assertNull("No card, button fill or hover fill",toggle.getBackground());
            assertEquals(Typeface.MONOSPACE,toggle.getTypeface());
            assertEquals(0,toggle.getMinimumHeight());
            assertEquals(0,toggle.getPaddingTop());assertEquals(0,toggle.getPaddingBottom());
            assertEquals(context.getResources().getQuantityString(R.plurals.open_code_commands,1,1)+", "+
                context.getResources().getQuantityString(R.plurals.open_code_tools,1,1),toggle.getText().toString());
            assertTrue(toggle.performClick());
            var details=(LinearLayout)group.getChildAt(1);
            assertEquals(View.VISIBLE,details.getVisibility());
            assertEquals(2,details.getChildCount());
            for(int i=0;i<2;i++){
                var block=(LinearLayout)details.getChildAt(i);
                assertEquals(FactoryStyle.CELL,((ColorDrawable)block.getBackground()).getColor());
                assertEquals(FactoryStyle.dp(context,14),block.getPaddingStart());
                assertEquals(" ",((TextView)block.getChildAt(0)).getText().toString());
                assertEquals(" ",((TextView)block.getChildAt(block.getChildCount()-1)).getText().toString());
                assertEquals(-1,block.getLayoutParams().width);
            }
            assertTrue(toggle.performClick());
            assertEquals(View.GONE,details.getVisibility());
        });
    }

    private static int spansInLastRow(LinearLayout rows){
        var text=((TextView)rows.getChildAt(rows.getChildCount()-1)).getText();
        return ((Spanned)text).getSpans(0,text.length(),ImageSpan.class).length;
    }
    private static JSONObject json(String text){
        try{return new JSONObject(text);}catch(org.json.JSONException error){throw new AssertionError(error);}
    }
}
