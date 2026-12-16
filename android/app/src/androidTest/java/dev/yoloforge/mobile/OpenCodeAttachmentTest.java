package dev.yoloforge.mobile;

import android.view.View;
import android.widget.Button;
import android.widget.ImageView;
import android.widget.LinearLayout;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.HashSet;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeAttachmentTest {
    @Test public void submittedImageOnlyPromptKeepsItsMarkerAndAttachmentTogether() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
            var transcript=new LinearLayout(context);
            transcript.setOrientation(LinearLayout.VERTICAL);
            var thumbnail=new ImageView(context);
            new OpenCodeTranscript(transcript).submittedPrompt("",FactoryStyle.MUTED,
                content->content.addView(thumbnail));

            assertEquals(1,transcript.getChildCount());
            var block=(LinearLayout)transcript.getChildAt(0);
            assertEquals(FactoryStyle.dp(context,6),block.getChildAt(0).getLayoutParams().width);
            assertSame(block.getChildAt(1),thumbnail.getParent());
        });
    }

    @Test public void imageControlStartsAtTheActivityMarker() throws Exception {
        var message=new JSONObject("""
            {"type":"assistant","content":[{"type":"tool","name":"read"},
              {"type":"file","name":"example.png","mime":"image/png","data":"AA=="}]}
            """);
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var transcript=new LinearLayout(context);
            transcript.setOrientation(LinearLayout.VERTICAL);
            transcript.setLayoutDirection(View.LAYOUT_DIRECTION_LTR);
            new OpenCodeTranscript(transcript,null,new HashSet<>(),file->{}).append(message);

            int width=FactoryStyle.dp(context,320);
            transcript.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED));
            transcript.layout(0,0,width,transcript.getMeasuredHeight());

            var group=(LinearLayout)transcript.getChildAt(0);
            var toggle=(Button)group.getChildAt(0);
            var strip=(LinearLayout)transcript.getChildAt(transcript.getChildCount()-1);
            var image=(ImageView)strip.getChildAt(0);
            assertEquals("Bild vergrößern: example.png",image.getContentDescription().toString());
            assertEquals(FactoryStyle.dp(context,80),image.getWidth());
            assertEquals(image.getWidth(),image.getHeight());
            int markerLeft=group.getLeft()+toggle.getLeft()+toggle.getPaddingStart();
            assertEquals(markerLeft,strip.getLeft()+image.getLeft());
        });
    }
}
