package dev.yoloforge.mobile;

import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.ArrayList;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class ConnectionHeaderViewTest {
    @Test public void componentTooltipSeparatesSyncResourcesActivityAndNotesWithBoldHeadings(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var info=new InfoTooltip("Runner","v1.2.3",java.util.List.of(),
                new InfoTooltip.Component("Online",FactoryStyle.GREEN,"Sync aktuell",
                    java.util.List.of("CPU 12 % · Host 30 %","RAM 98 MiB (358 MiB)"),"Reviewer","Example notice"));
            for(int width:new int[]{240,360}){
                var content=FactoryStyle.componentTooltipContent(context,info);
                int pixels=FactoryStyle.dp(context,width);
                content.measure(View.MeasureSpec.makeMeasureSpec(pixels,View.MeasureSpec.AT_MOST),
                    View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED));
                content.layout(0,0,content.getMeasuredWidth(),content.getMeasuredHeight());
                assertTrue(content.getMeasuredWidth()<=pixels);
                var heading=(LinearLayout)content.getChildAt(0);
                var name=(TextView)heading.getChildAt(0);
                var pill=(TextView)heading.getChildAt(1);
                assertTrue(name.getTypeface().isBold());
                assertTrue(pill.getLeft()>=name.getRight());
                assertEquals("Online",pill.getText().toString());
                var version=(TextView)content.getChildAt(1);
                assertEquals("v1.2.3",version.getText().toString());
                assertEquals(FactoryStyle.MUTED,version.getCurrentTextColor());
                assertTrue(version.getTextSize()<name.getTextSize());
                assertTrue(version.getTop()>=heading.getBottom());
                int index=2;
                for(var section:info.componentSections()){
                    var sectionTitle=(TextView)content.getChildAt(index++);
                    var body=(TextView)content.getChildAt(index++);
                    assertEquals(section.title(),sectionTitle.getText().toString());
                    assertTrue(sectionTitle.getTypeface().isBold());
                    assertEquals(FactoryStyle.dp(context,8),sectionTitle.getPaddingTop());
                    assertEquals(section.body(),body.getText().toString());
                    assertTrue(body.getTop()>=sectionTitle.getBottom());
                }
                assertEquals(index,content.getChildCount());
            }
        });
    }

    @Test public void fourColumnsFitAfterResizeAndKeepAllRunnersAndActions(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var header=new ConnectionHeaderView(context);
            var items=new ArrayList<ConnectionHeader.Item>();
            for(int i=0;i<6;i++)items.add(new ConnectionHeader.Item("runner:"+i,
                "Runner with a very long name "+i,"1.2.3",R.drawable.ic_desktop,
                FactoryStyle.GREEN,ProjectSync.Status.CURRENT,"Full runner details "+i));
            var opened=new AtomicReference<String>();
            header.render(items,opened::set);
            for(int width:new int[]{240,320,600,280}){
                int pixels=FactoryStyle.dp(context,width);
                header.measure(View.MeasureSpec.makeMeasureSpec(pixels,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(1000,View.MeasureSpec.AT_MOST));
                header.layout(0,0,header.getMeasuredWidth(),header.getMeasuredHeight());
                var row=(LinearLayout)header.getChildAt(0);
                assertEquals(6,row.getChildCount());
                assertTrue(row.getChildAt(3).getRight()<=pixels);
                assertTrue(row.getChildAt(4).getRight()>pixels);
                for(int i=0;i<6;i++){
                    var card=(LinearLayout)row.getChildAt(i);
                    assertEquals(pixels/4,card.getWidth());
                    assertTrue(card.getHeight()>=FactoryStyle.dp(context,48));
                    assertEquals(4,card.getChildCount());
                    assertEquals(items.get(i).hint(),card.getContentDescription());
                    assertTrue(card.getChildAt(0) instanceof ImageView);
                    View syncBar=card.getChildAt(1);
                    assertFalse(syncBar instanceof TextView);
                    assertEquals(FactoryStyle.dp(context,16),syncBar.getWidth());
                    assertEquals(FactoryStyle.dp(context,4),syncBar.getHeight());
                    assertNotNull(syncBar.getBackground());
                    assertEquals(items.get(i).name(),((TextView)card.getChildAt(2)).getText().toString());
                    assertEquals("1.2.3",((TextView)card.getChildAt(3)).getText().toString());
                    for(int line=1;line<4;line++)
                        assertTrue(card.getChildAt(line-1).getBottom()<=card.getChildAt(line).getTop());
                }
                header.scrollTo(row.getWidth(),0);
                assertTrue(header.getScrollX()>0);
                assertTrue(row.getChildAt(5).getRight()-header.getScrollX()<=header.getWidth());
                row.getChildAt(5).performClick();
                assertEquals("runner:5",opened.get());
            }
            // Same display data must still accept an updated navigation callback.
            int offset=header.getScrollX();
            header.render(items,key->opened.set("new:"+key));
            assertEquals(offset,header.getScrollX());
            ((LinearLayout)header.getChildAt(0)).getChildAt(0).performClick();
            assertEquals("new:runner:0",opened.get());
        });
    }

    @Test public void syncBarUsesStatusColorAndReservesSpaceWithoutProject(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var context=instrumentation.getTargetContext();
            var header=new ConnectionHeaderView(context);
            for(ProjectSync.Status status:ProjectSync.Status.values()){
                header.render(java.util.List.of(new ConnectionHeader.Item("factory","Factory","1.2.3",
                    R.drawable.ic_factory,FactoryStyle.GREEN,status,"Factory · "+status.label)),key->{});
                var card=(LinearLayout)((LinearLayout)header.getChildAt(0)).getChildAt(0);
                var bar=card.getChildAt(1);
                var background=(android.graphics.drawable.GradientDrawable)bar.getBackground();
                assertEquals(status.color(),background.getColor().getDefaultColor());
                assertTrue(card.getContentDescription().toString().contains(status.label));
            }
            header.render(java.util.List.of(new ConnectionHeader.Item("factory","Factory","1.2.3",
                R.drawable.ic_factory,FactoryStyle.GREEN,null,"Factory")),key->{});
            var card=(LinearLayout)((LinearLayout)header.getChildAt(0)).getChildAt(0);
            assertEquals(4,card.getChildCount());
            assertNull(card.getChildAt(1).getBackground());
            assertEquals("Factory",((TextView)card.getChildAt(2)).getText().toString());
        });
    }
}
