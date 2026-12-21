package dev.yoloforge.mobile;

import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeReviewTest {
    @Test public void showsRecognizedDecisionsOnceAndKeepsOtherReplies() throws Exception {
        String approval="{\"action\":\"approve\"}";
        var approve=reply(approval);
        var rework=reply("{\"action\":\"rework\",\"problem\":\"Draft lost\",",
            "\"evidence\":\"Closing clears it\",\"followup\":\"Keep the draft\"}");
        var invalid=new JSONObject().put("type","assistant").put("finish","stop")
            .put("text","{\"action\":\"approve\",\"extra\":\"Keep this\"}");
        var interrupted=new JSONObject(approve.toString()).put("finish","length");
        var reviewer=new JSONObject().put("role","reviewer");
        var implementer=new JSONObject().put("role","implementer");
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var rows=new LinearLayout(context);
            var transcript=new OpenCodeTranscript(rows,reviewer);
            transcript.append(approve);
            transcript.append(rework);
            var text=new ArrayList<String>();
            collect(rows,text);
            assertEquals(List.of(context.getString(R.string.phase_approved),
                context.getString(R.string.open_code_review_rework),"Draft lost",
                context.getString(R.string.open_code_review_evidence,"Closing clears it"),
                context.getString(R.string.open_code_review_followup,"Keep the draft")),text);

            rows.removeAllViews();
            transcript.append(invalid);
            transcript.append(interrupted);
            new OpenCodeTranscript(rows,implementer).append(approve);
            text.clear();
            collect(rows,text);
            assertEquals(List.of(invalid.optString("text"),approval,approval),text);
        });
    }

    private static JSONObject reply(String... texts) throws Exception {
        var content=new JSONArray();
        for(String text:texts)content.put(new JSONObject().put("type","text").put("text",text));
        return new JSONObject().put("type","assistant").put("finish","stop").put("content",content);
    }

    private static void collect(View view,List<String> text){
        if(view instanceof TranscriptPanelView panel){
            panel.textBlocks().stream().filter(value->!value.isBlank()).forEach(text::add);
            return;
        }
        if(view instanceof TranscriptRichTextView rich){
            rich.textBlocks().stream().filter(value->!value.isBlank()).forEach(text::add);
            return;
        }
        if(view instanceof TextView row&&!row.getText().toString().isBlank())text.add(row.getText().toString());
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++)collect(group.getChildAt(i),text);
    }
}
