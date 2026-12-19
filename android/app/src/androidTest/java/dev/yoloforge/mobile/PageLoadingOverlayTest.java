package dev.yoloforge.mobile;

import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import static org.junit.Assert.*;

public class PageLoadingOverlayTest {
    @Test public void structuredSkeletonsPaintHeadersAboveEveryColumn(){
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
            float density=context.getResources().getDisplayMetrics().density;
            int width=Math.round(1000*density),height=Math.round(400*density);
            for(ContentSkeleton.Kind kind:new ContentSkeleton.Kind[]{
                ContentSkeleton.Kind.OVERVIEW,ContentSkeleton.Kind.INFRASTRUCTURE}){
                ContentSkeleton skeleton=new ContentSkeleton(context,kind);
                skeleton.layout(0,0,width,height);
                var bitmap=android.graphics.Bitmap.createBitmap(width,height,android.graphics.Bitmap.Config.ARGB_8888);
                skeleton.draw(new android.graphics.Canvas(bitmap));
                int columns=kind==ContentSkeleton.Kind.OVERVIEW?4:3;
                float columnWidth=(1000-32-16*(columns-1))/(float)columns;
                for(int column=0;column<columns;column++){
                    float x=16+column*(columnWidth+16);
                    // Header and card are distinct, with a transparent gap between them.
                    assertTrue(android.graphics.Color.alpha(bitmap.getPixel(
                        Math.round((x+columnWidth/2)*density),Math.round(30*density)))>0);
                    float cardTop=kind==ContentSkeleton.Kind.OVERVIEW?88:62;
                    assertEquals(FactoryStyle.CELL,bitmap.getPixel(
                        Math.round((x+8)*density),Math.round((cardTop+32)*density)));
                    assertEquals(0,android.graphics.Color.alpha(bitmap.getPixel(
                        Math.round((x+columnWidth/2)*density),Math.round((cardTop-6)*density))));
                }
                bitmap.recycle();
            }
        });
    }

    @Test public void contentLoadingIsOpaqueAndNeutralForEveryLayout(){
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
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
            var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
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
