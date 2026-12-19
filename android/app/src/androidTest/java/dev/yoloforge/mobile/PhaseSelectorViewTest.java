package dev.yoloforge.mobile;

import android.view.View;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.List;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class PhaseSelectorViewTest {
    @Test public void actionsAddedLaterStayBeforeOverflow(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var header=new android.widget.LinearLayout(context);
            var back=new android.widget.ImageButton(context);
            var menu=new android.widget.ImageButton(context);
            var later=new android.widget.ImageButton(context);
            HeaderNavigation.addAction(header,back,false);
            HeaderNavigation.addAction(header,menu,true);
            HeaderNavigation.addAction(header,later,false);
            assertSame(back,header.getChildAt(0));
            assertSame(later,header.getChildAt(1));
            assertSame(menu,header.getChildAt(2));
        });
    }
    @Test public void narrowAndLargeFontLayoutsKeepSelectionAndStatusSeparate(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            for(int width:new int[]{240,320,600}){
                var context=instrumentation.getTargetContext();
                var status=FactoryStyle.statusPill(context,"Warte auf Runner-Rückmeldung",FactoryStyle.BLUE);
                status.setSingleLine(true);status.setEllipsize(android.text.TextUtils.TruncateAt.END);
                status.setTextSize(24);
                var row=new PhaseSelectorView(context,status);
                row.selector.setTextSize(24);
                row.render(List.of(new PhaseSelectorView.Entry("Implementer mit langem Titel",
                    R.drawable.ic_lightbulb,FactoryStyle.BLUE,true,()->{},List.of())));
                int pixels=FactoryStyle.dp(context,width);
                row.measure(View.MeasureSpec.makeMeasureSpec(pixels,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(1000,View.MeasureSpec.AT_MOST));
                row.layout(0,0,row.getMeasuredWidth(),row.getMeasuredHeight());
                assertTrue(row.selector.getWidth()<=pixels/2);
                assertTrue(row.selector.getRight()<=row.getChildAt(1).getLeft());
                assertTrue(status.getRight()<=row.getChildAt(1).getWidth());
                assertNotNull(row.selector.getCompoundDrawablesRelative()[0]);
                assertNotNull(row.selector.getCompoundDrawablesRelative()[2]);
                assertEquals(row.selector.getWidth(),row.getChildAt(1).getWidth());
                assertEquals(row.getChildAt(1).getWidth()-FactoryStyle.dp(context,8),status.getWidth());
                assertTrue(row.selector.getHeight()>=FactoryStyle.dp(context,64));
                assertEquals(FactoryStyle.dp(context,8),row.getPaddingTop());
                assertEquals(FactoryStyle.dp(context,8),row.getPaddingBottom());
                assertTrue(row.selector.getTop()>=row.getPaddingTop());
                assertTrue(row.getHeight()-row.selector.getBottom()>=row.getPaddingBottom());
                assertTrue(row.getMeasuredHeight()>=FactoryStyle.dp(context,80));
            }
        });
    }
    @Test public void selectorBackgroundIsLighterThanTheRow(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var row=new PhaseSelectorView(context,FactoryStyle.statusPill(context,"Bereit",FactoryStyle.GREEN));
            var background=(android.graphics.drawable.RippleDrawable)row.selector.getBackground();
            var fill=(android.graphics.drawable.GradientDrawable)background.getDrawable(0);
            assertEquals(FactoryStyle.CELL,fill.getColor().getDefaultColor());
            assertTrue(android.graphics.Color.luminance(FactoryStyle.CELL)>
                android.graphics.Color.luminance(FactoryStyle.SHELL));
        });
    }
}
