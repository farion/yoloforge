package dev.yoloforge.mobile;

import android.view.View;
import android.widget.LinearLayout;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class OpenCodeActivityScrollTest {
    @Test public void openingActivityRevealsItsEndInsteadOfTheTranscriptTail() throws Exception {
        var tool=new JSONObject().put("type","shell").put("id","tool").put("command","check")
            .put("output",new JSONObject().put("output","Tool output line\n".repeat(45)+"End of tool output"));
        var later=new JSONObject().put("type","assistant").put("id","later").put("text","Later message");
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var viewport=new ConversationViewport(context);
            var rows=new LinearLayout(context);
            rows.setOrientation(LinearLayout.VERTICAL);
            viewport.scroll.addView(rows);
            var transcript=new OpenCodeTranscript(rows);
            transcript.append(tool);
            transcript.append(later);
            transcript.finish(false);
            int width=FactoryStyle.dp(context,360),height=FactoryStyle.dp(context,300);
            Runnable layout=()->{
                viewport.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(height,View.MeasureSpec.EXACTLY));
                viewport.layout(0,0,width,height);
            };
            layout.run();
            assertEquals(0,viewport.scroll.getScrollY());
            var group=(LinearLayout)rows.getChildAt(0);
            assertTrue(group.getChildAt(0).performClick());
            layout.run();
            // This isolated hierarchy has no window observer until it is attached.
            group.getChildAt(1).getViewTreeObserver().dispatchOnPreDraw();
            assertTrue(viewport.scroll.getScrollY()>0);
            assertEquals(group.getBottom(),viewport.scroll.getScrollY()+height);
            assertTrue(viewport.scroll.canScrollVertically(1));
        });
    }
}
