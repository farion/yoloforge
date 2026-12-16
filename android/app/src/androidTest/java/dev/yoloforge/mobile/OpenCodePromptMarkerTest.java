package dev.yoloforge.mobile;

import android.graphics.drawable.ColorDrawable;
import android.widget.LinearLayout;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static dev.yoloforge.mobile.FactoryStyle.BLUE;
import static dev.yoloforge.mobile.FactoryStyle.MUTED;
import static org.junit.Assert.*;

public final class OpenCodePromptMarkerTest {
    @Test public void reportsOnlyAfterAddingABlueMarker()throws Exception{
        var nativePrompt=new JSONObject().put("type","user").put("text","Prompt");
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var rows=new LinearLayout(instrumentation.getTargetContext());
            var renderer=new OpenCodeTranscript(rows);
            int[] reports={0};
            Runnable report=()->{
                var block=(LinearLayout)rows.getChildAt(rows.getChildCount()-1);
                assertEquals(BLUE,((ColorDrawable)block.getChildAt(0).getBackground()).getColor());
                reports[0]++;
            };
            renderer.onBluePromptRendered(report);
            renderer.submittedPrompt("Prompt",MUTED);
            renderer.onBluePromptRendered(report);
            renderer.submittedPrompt("",BLUE);
            assertEquals(0,reports[0]);

            renderer.onBluePromptRendered(report);
            renderer.submittedPrompt("Prompt",BLUE);
            renderer.onBluePromptRendered(report);
            renderer.append(nativePrompt);
            renderer.append(nativePrompt); // No callback leaked to the next row.
            assertEquals(2,reports[0]);
        });
    }
}
