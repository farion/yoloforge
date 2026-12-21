package dev.yoloforge.mobile;

import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import org.junit.Rule;

import static org.junit.Assert.*;

public final class ConversationViewportTest {
    @Rule public final AttachedActivityViews host=new AttachedActivityViews();
    @Test public void neutralLoadingDoesNotResizeTheTranscript(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var viewport=new ConversationViewport(host.context());
            host.attach(viewport);
            ContentSkeleton spinner=null;
            for(int i=0;i<viewport.getChildCount();i++)
                if(viewport.getChildAt(i) instanceof ContentSkeleton bar)spinner=bar;
            assertNotNull(spinner);
            assertEquals(View.VISIBLE,spinner.getVisibility());
            assertEquals(View.INVISIBLE,viewport.scroll.getVisibility());

            viewport.showLoading(true);
            viewport.measure(View.MeasureSpec.makeMeasureSpec(480,View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(620,View.MeasureSpec.EXACTLY));
            viewport.layout(0,0,480,620);
            assertEquals(View.VISIBLE,spinner.getVisibility());
            assertEquals(240,(spinner.getLeft()+spinner.getRight())/2,1.0);
            assertEquals(0,spinner.getTop());
            assertEquals(480,viewport.scroll.getWidth());
            assertEquals(620,viewport.scroll.getHeight());
            viewport.showLoading(false);
            assertEquals(View.GONE,spinner.getVisibility());
            assertEquals(View.VISIBLE,viewport.scroll.getVisibility());
        });
    }

    @Test public void loadingExcludesContentHintAndJumpActionAcrossUpdates(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=host.context();
            var viewport=new ConversationViewport(context);
            host.attach(viewport);
            var messages=new LinearLayout(context);
            messages.setOrientation(LinearLayout.VERTICAL);
            viewport.scroll.addView(messages);
            var message=new TextView(context);message.setText("Already rendered content");
            messages.addView(message,new LinearLayout.LayoutParams(-1,2000));
            Runnable layout=()->{
                viewport.measure(View.MeasureSpec.makeMeasureSpec(480,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(620,View.MeasureSpec.EXACTLY));
                viewport.layout(0,0,480,620);
            };
            View jump=viewport.getChildAt(3);
            viewport.showLoading(false);
            layout.run();
            viewport.scroll.scrollTo(0,300);
            assertEquals(View.VISIBLE,jump.getVisibility());
            for(int i=0;i<2;i++){
                viewport.showLoading(true);
                viewport.showPromptHint(true);
                messages.addView(new TextView(context));
                layout.run();
                assertEquals(View.VISIBLE,viewport.getChildAt(1).getVisibility());
                assertEquals(View.INVISIBLE,viewport.scroll.getVisibility());
                assertEquals(View.GONE,viewport.startPanel.getVisibility());
                assertEquals(View.INVISIBLE,jump.getVisibility());
                assertEquals(300,viewport.scroll.getScrollY());
                assertSame(message,messages.getChildAt(0));
                viewport.showLoading(false);
                assertEquals(View.GONE,viewport.getChildAt(1).getVisibility());
                assertEquals(View.VISIBLE,viewport.scroll.getVisibility());
                assertEquals(View.VISIBLE,jump.getVisibility());
                assertEquals(300,viewport.scroll.getScrollY());
            }
            viewport.showPromptHint(true);
            assertEquals(View.VISIBLE,viewport.startPanel.getVisibility());
        });
    }
}
