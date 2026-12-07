package dev.yoloforge.mobile;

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
        message.getJSONObject("retry").getJSONObject("error").put("message",detail);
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
            assertNotNull(findText(transcript,"provider.transport"));
            assertNotNull(findText(transcript,"1796677127832"));
            assertNotNull(findText(transcript,"msg_retry"));

            var fallback=new LinearLayout(context);
            new OpenCodeTranscript(fallback).append(malformed);
            assertNull(findText(fallback,heading));
            assertNotNull(findText(fallback,"provider.transport"));
        });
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
