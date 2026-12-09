package dev.yoloforge.mobile;

import android.view.View;
import android.widget.ProgressBar;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;

import static org.junit.Assert.*;

public final class ConversationViewportTest {
    @Test public void loadingIndicatorIsCenteredWithoutResizingTheTranscript(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var viewport=new ConversationViewport(instrumentation.getTargetContext());
            ProgressBar spinner=null;
            for(int i=0;i<viewport.getChildCount();i++)
                if(viewport.getChildAt(i) instanceof ProgressBar bar)spinner=bar;
            assertNotNull(spinner);
            assertEquals(View.GONE,spinner.getVisibility());

            viewport.showLoading(true);
            viewport.measure(View.MeasureSpec.makeMeasureSpec(480,View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(620,View.MeasureSpec.EXACTLY));
            viewport.layout(0,0,480,620);
            assertEquals(View.VISIBLE,spinner.getVisibility());
            assertEquals(240,(spinner.getLeft()+spinner.getRight())/2,1.0);
            assertEquals(310,(spinner.getTop()+spinner.getBottom())/2,1.0);
            assertEquals(480,viewport.scroll.getWidth());
            assertEquals(620,viewport.scroll.getHeight());
            viewport.showLoading(false);
            assertEquals(View.GONE,spinner.getVisibility());
        });
    }
}
