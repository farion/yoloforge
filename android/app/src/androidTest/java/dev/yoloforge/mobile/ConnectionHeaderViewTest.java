package dev.yoloforge.mobile;

import android.view.View;
import android.view.ViewGroup;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.ArrayList;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

/** Stateless layout/interaction tests: no Activity or Factory service is started. */
@RunWith(AndroidJUnit4.class)
public class ConnectionHeaderViewTest {
    @Test public void allEntriesStayInOneScrollableRowAndOpenTheirOwnDetails(){
        var instrument=InstrumentationRegistry.getInstrumentation();
        instrument.runOnMainSync(()->{
            for(int width:new int[]{240,600}){
                ConnectionHeaderView strip=new ConnectionHeaderView(instrument.getTargetContext());
                var items=new ArrayList<ConnectionHeader.Item>();
                for(int i=0;i<20;i++)items.add(new ConnectionHeader.Item("runner:"+i,"Runner "+i,"1.2.3",
                    R.drawable.ic_cpu,FactoryStyle.GREEN,ProjectSync.Status.CURRENT,"Runner "+i+" · Synchron"));
                String[] clicked={null};
                strip.render(items,key->clicked[0]=key);
                strip.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(1000,View.MeasureSpec.AT_MOST));
                strip.layout(0,0,strip.getMeasuredWidth(),strip.getMeasuredHeight());
                ViewGroup row=(ViewGroup)strip.getChildAt(0);
                assertEquals(20,row.getChildCount());
                assertTrue(row.getWidth()>strip.getWidth());
                View first=row.getChildAt(0),last=row.getChildAt(19);
                assertEquals(first.getTop(),last.getTop());
                assertTrue(first.getHeight()>=FactoryStyle.dp(strip.getContext(),48));
                strip.scrollTo(row.getWidth(),0);
                assertTrue(strip.getScrollX()>0);
                assertTrue(last.getRight()-strip.getScrollX()<=strip.getWidth());
                last.performClick();
                assertEquals("runner:19",clicked[0]);
                int offset=strip.getScrollX();
                strip.render(items,key->clicked[0]="updated:"+key);
                assertEquals(offset,strip.getScrollX());
                last.performClick();
                assertEquals("updated:runner:19",clicked[0]);
            }
        });
    }
}
