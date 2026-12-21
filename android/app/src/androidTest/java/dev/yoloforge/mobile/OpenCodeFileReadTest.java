package dev.yoloforge.mobile;

import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeFileReadTest {
    private static JSONObject tool(String name,String text)throws Exception{
        return new JSONObject().put("type","tool").put("name",name).put("state",new JSONObject()
            .put("status","completed").put("content",new JSONArray()
                .put(new JSONObject().put("type","text").put("text",text))));
    }

    @Test public void marksOnlyNativeFileReadAndKeepsItsSourceText()throws Exception{
        String file="Read file project_sync.rs, lines 25-26\n25:         }\n26:         assert!(ready);";
        String directory="Read directory crates, entries 1-2\nfactory-core/";
        String patch="Success. Updated the following files:\nM project_sync.rs";
        var message=new JSONObject().put("type","assistant").put("content",new JSONArray()
            .put(tool("read",file)).put(tool("read",directory)).put(tool("patch",patch)).put(tool("shell",file)));
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var transcript=new LinearLayout(context);
            var renderer=new OpenCodeTranscript(transcript);
            renderer.append(message,"reads");
            renderer.finish();
            ((Button)((LinearLayout)transcript.getChildAt(0)).getChildAt(0)).performClick();

            assertEquals(1,countText(transcript,context.getString(R.string.open_code_file_read)));
            assertEquals(2,countText(transcript,file));
            assertEquals(1,countText(transcript,directory));
            assertEquals(1,countText(transcript,patch));
        });
    }

    private static int countText(View view,String text){
        if(view instanceof ToolCardView tool)return (int)tool.textBlocks().stream().filter(text::equals).count();
        if(view instanceof TextView row)return text.contentEquals(row.getText())?1:0;
        int count=0;
        if(view instanceof ViewGroup group)for(int i=0;i<group.getChildCount();i++)count+=countText(group.getChildAt(i),text);
        return count;
    }
}
