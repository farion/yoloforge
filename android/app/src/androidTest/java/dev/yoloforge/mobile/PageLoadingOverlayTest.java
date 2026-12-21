package dev.yoloforge.mobile;

import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import org.junit.Rule;
import static org.junit.Assert.*;

public class PageLoadingOverlayTest {
    @Rule public final AttachedActivityViews host=new AttachedActivityViews();
    @Test public void contentLoadingIsOpaqueAndNeutralForEveryLayout(){
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=host.context();
            for(ContentSkeleton.Kind kind:ContentSkeleton.Kind.values()){
                FrameLayout frame=new FrameLayout(context);
                LinearLayout surface=new LinearLayout(context);surface.setOrientation(LinearLayout.VERTICAL);
                frame.addView(surface,new FrameLayout.LayoutParams(-1,-1));
                LinearLayout header=new LinearLayout(context);
                surface.addView(header,new LinearLayout.LayoutParams(-1,54));
                Button back=new Button(context);header.addView(back);
                TextView old=new TextView(context);old.setText("Previous project");
                surface.addView(old);
                PageLoadingOverlay overlay=new PageLoadingOverlay(frame,surface,header,back,kind);
                host.attach(frame);
                frame.measure(View.MeasureSpec.makeMeasureSpec(360,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(640,View.MeasureSpec.EXACTLY));
                frame.layout(0,0,360,640);
                assertEquals(FactoryStyle.PANEL,((android.graphics.drawable.ColorDrawable)overlay.getBackground()).getColor());
                assertTrue(overlay.getChildAt(0) instanceof ContentSkeleton);
                assertFalse(overlay.getChildAt(0).isClickable());
                assertTrue(back.isEnabled());
                overlay.dismiss();assertNull(overlay.getParent());
            }
        });
    }
    @Test public void dimsContentOnlyAndRestoresHeaderAvailability(){
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=host.context();
            FrameLayout frame=new FrameLayout(context);frame.setPadding(5,20,5,12);
            LinearLayout surface=new LinearLayout(context);surface.setOrientation(LinearLayout.VERTICAL);
            frame.addView(surface,new FrameLayout.LayoutParams(-1,-1));
            LinearLayout header=new LinearLayout(context);
            surface.addView(header,new LinearLayout.LayoutParams(-1,54));
            Button back=new Button(context);header.addView(back);
            TextView title=new TextView(context);title.setText("Intents");header.addView(title);
            Button refresh=new Button(context);header.addView(refresh);
            Button unavailable=new Button(context);unavailable.setEnabled(false);header.addView(unavailable);
            View body=new View(context);surface.addView(body,new LinearLayout.LayoutParams(-1,0,1));
            host.attach(frame);
            Runnable layout=()->{
                frame.measure(View.MeasureSpec.makeMeasureSpec(360,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(640,View.MeasureSpec.EXACTLY));
                frame.layout(0,0,360,640);
            };
            layout.run();
            PageLoadingOverlay overlay=new PageLoadingOverlay(frame,surface,header,back);
            layout.run();
            assertEquals("Intents",title.getText().toString());
            assertTrue(back.isEnabled());assertFalse(refresh.isEnabled());assertFalse(unavailable.isEnabled());
            assertTrue(overlay.getTop()>=surface.getTop()+header.getBottom());
            assertEquals(surface.getBottom(),overlay.getBottom());
            assertEquals(surface.getWidth(),overlay.getWidth());
            assertEquals(1,overlay.getChildCount());
            refresh.setEnabled(true);
            Button lateAction=new Button(context);header.addView(lateAction);
            header.getViewTreeObserver().dispatchOnPreDraw();
            assertFalse(refresh.isEnabled());assertFalse(lateAction.isEnabled());assertTrue(back.isEnabled());
            overlay.dismiss();
            assertNull(overlay.getParent());
            assertTrue(refresh.isEnabled());assertFalse(unavailable.isEnabled());
            assertTrue(lateAction.isEnabled());
        });
    }
}
