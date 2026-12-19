package dev.yoloforge.mobile;

import android.graphics.Paint;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeRetryTest {
    @Test public void showsRetryWarningAndKeepsNativeFieldsInDetails() throws Exception {
        String detail="Connection lost while reading the response: ECONNRESET";
        var message=new JSONObject("{\"type\":\"assistant\",\"id\":\"msg_retry\",\"agent\":\"build\",\"content\":[],"
            +"\"retry\":{\"at\":1796677127832,\"attempt\":2,\"error\":{\"type\":\"provider.transport\",\"status\":200}}}");
        var error=message.getJSONObject("retry").getJSONObject("error");
        error.put("message",detail);
        error.put("response",new JSONObject().put("body","{\"error\":{\"code\":\"server_error\",\"param\":null}}"));
        var failed=new JSONObject().put("type","assistant").put("error",error);
        var malformed=new JSONObject(message.toString());
        malformed.getJSONObject("retry").put("attempt","2");
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var transcript=new LinearLayout(context);
            var renderer=new OpenCodeTranscript(transcript);
            renderer.append(message);
            String heading=context.getString(R.string.open_code_retry_scheduled,2L);
            assertEquals(FactoryStyle.AMBER,findText(transcript,heading).getCurrentTextColor());
            assertNotNull(findText(transcript,detail));
            assertNull(findText(transcript,"provider.transport"));
            ((Button)findText(transcript,context.getString(R.string.open_code_details))).performClick();
            assertNotNull(findText(transcript,context.getString(R.string.open_code_error_type,"provider.transport")));
            assertNotNull(findText(transcript,context.getString(R.string.open_code_http_status,"200")));
            assertDetailsLink(transcript);
            assertNull(findText(transcript,"msg_retry"));
            assertNull(findText(transcript,"server_error"));

            var failure=new LinearLayout(context);
            new OpenCodeTranscript(failure).append(failed);
            assertEquals(FactoryStyle.RED,findText(failure,context.getString(R.string.open_code_model_request_failed)).getCurrentTextColor());
            assertNotNull(findText(failure,detail));
            assertNull(findText(failure,"provider.transport"));
            ((Button)findText(failure,context.getString(R.string.open_code_details))).performClick();
            assertDetailsLink(failure);
            assertNull(findText(failure,"server_error"));

            var fallback=new LinearLayout(context);
            new OpenCodeTranscript(fallback).append(malformed);
            assertNull(findText(fallback,heading));
            assertNotNull(findText(fallback,"provider.transport"));
        });
        String fields=OpenCodeTranscript.diagnosticFields(message);
        assertTrue(fields.contains("id: msg_retry"));
        assertTrue(fields.contains("at: 1796677127832"));
        assertTrue(fields.contains("code: server_error"));
        assertTrue(fields.contains("param: null"));
        assertFalse(fields.contains("\"error\":"));
    }

    @Test public void intentionalStepInterruptionIsNotAModelOrTurnFailure() throws Exception {
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        for(boolean interrupted:new boolean[]{true,false}){
            String detail=interrupted?"Step interrupted":"Connection interrupted: ECONNRESET";
            var error=new JSONObject().put("message",detail).put("type","provider.transport").put("status",200);
            var marker=new JSONObject().put("type","idle").put("id","idle_interrupt")
                .put("time",new JSONObject().put("created",1)).put("outcome",interrupted?"interrupted":"failed").put("error",error);
            for(var message:new JSONObject[]{
                new JSONObject().put("type","assistant").put("id","msg_interrupt").put("error",error),
                marker,
                new JSONObject().put("type","assistant").put("id","msg_marker").put("_factory_turn_marker",marker)
            }){
                instrumentation.runOnMainSync(()->{
                    var context=instrumentation.getTargetContext();
                    var transcript=new LinearLayout(context);
                    new OpenCodeTranscript(transcript).append(message);
                    var modelFailure=findText(transcript,context.getString(R.string.open_code_model_request_failed));
                    var turnFailure=findText(transcript,context.getString(R.string.open_code_turn_failed));
                    if(interrupted){
                        assertNull(modelFailure);assertNull(turnFailure);
                        assertEquals(FactoryStyle.MUTED,findText(transcript,
                            context.getString(R.string.open_code_turn_interrupted)).getCurrentTextColor());
                    }else{
                        assertNotNull(modelFailure!=null?modelFailure:turnFailure);
                        assertEquals(FactoryStyle.RED,(modelFailure!=null?modelFailure:turnFailure).getCurrentTextColor());
                    }
                    assertNotNull(findText(transcript,detail));
                    ((Button)findText(transcript,context.getString(R.string.open_code_details))).performClick();
                    assertDetailsLink(transcript);
                });
            }
        }
    }

    private static void assertDetailsLink(View transcript){
        TextView link=findText(transcript,transcript.getContext().getString(R.string.open_code_open_technical_details));
        assertNotNull(link);
        assertFalse(link instanceof Button);
        assertEquals(FactoryStyle.BLUE,link.getCurrentTextColor());
        assertTrue((link.getPaintFlags()&Paint.UNDERLINE_TEXT_FLAG)!=0);
        assertTrue(link.isClickable());
        assertTrue(link.isFocusable());
    }

    private static TextView findText(View view,String text){
        if(view.getVisibility()!=View.VISIBLE)return null;
        if(view instanceof TextView row&&row.getText().toString().contains(text))return row;
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++){
            TextView found=findText(group.getChildAt(i),text);
            if(found!=null)return found;
        }
        return null;
    }
}
