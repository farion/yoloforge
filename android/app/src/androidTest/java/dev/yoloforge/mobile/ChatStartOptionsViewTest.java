package dev.yoloforge.mobile;

import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.Spinner;
import android.widget.TextView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.List;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

/** Layout only: no Activity, network or Factory service. */
@RunWith(AndroidJUnit4.class)
public class ChatStartOptionsViewTest {
    @Test public void labelledNativeFieldsStaySeparatedOnNarrowAndWideScreens(){
        var instrument=InstrumentationRegistry.getInstrumentation();
        instrument.runOnMainSync(()->{
            for(int width:new int[]{240,600}){
                ChatStartOptionsView fields=new ChatStartOptionsView(instrument.getTargetContext());
                Spinner runner=fields.picker("Runner",List.of("Laptop","Desktop"));
                Spinner model=fields.picker("Modell",List.of("Default Modell","Anderes Modell"));
                boolean[] opened={false};
                fields.mcps(()->opened[0]=true);
                fields.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(2000,View.MeasureSpec.AT_MOST));
                fields.layout(0,0,fields.getMeasuredWidth(),fields.getMeasuredHeight());
                int previousBottom=0;
                for(int i=0;i<3;i++){
                    ViewGroup group=(ViewGroup)fields.getChildAt(i);
                    TextView label=(TextView)group.getChildAt(0);
                    View control=group.getChildAt(1);
                    assertEquals(List.of("Runner","Modell","MCPs").get(i),label.getText().toString());
                    assertEquals(control.getId(),label.getLabelFor());
                    assertTrue(control.getHeight()>=FactoryStyle.dp(fields.getContext(),48));
                    assertTrue(control.getTop()>=label.getBottom());
                    if(i>0)assertTrue(group.getTop()-previousBottom>=FactoryStyle.dp(fields.getContext(),16));
                    previousBottom=group.getBottom();
                }
                assertEquals("Default Modell",model.getSelectedItem());
                runner.setSelection(1);
                assertEquals("Desktop",runner.getSelectedItem());
                Button mcps=(Button)((ViewGroup)fields.getChildAt(2)).getChildAt(1);
                mcps.performClick();
                assertTrue(opened[0]);
            }
        });
    }

    @Test public void factoryRunnerAlsoHasAVisibleLabel(){
        var instrument=InstrumentationRegistry.getInstrumentation();
        instrument.runOnMainSync(()->{
            ChatStartOptionsView fields=new ChatStartOptionsView(instrument.getTargetContext());
            fields.runner("Factory");
            ViewGroup group=(ViewGroup)fields.getChildAt(0);
            assertEquals("Runner",((TextView)group.getChildAt(0)).getText().toString());
            assertEquals("Factory",((TextView)group.getChildAt(1)).getText().toString());
        });
    }
}
