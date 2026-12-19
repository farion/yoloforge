package dev.yoloforge.mobile;

import android.animation.ValueAnimator;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.PorterDuffColorFilter;
import android.graphics.drawable.Drawable;
import android.view.animation.Animation;
import android.view.animation.Transformation;
import android.widget.ImageView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class AgentNavigationTest {
    private static int centerColor(Drawable background,int... state){
        background.setState(state);
        background.setBounds(0,0,40,40);
        Bitmap bitmap=Bitmap.createBitmap(40,40,Bitmap.Config.ARGB_8888);
        background.draw(new Canvas(bitmap));
        return bitmap.getPixel(20,20);
    }

    @Test public void agentButtonsAreNeutralWhileAddActionsRemainPrimary(){
        var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
        Drawable background=FactoryStyle.agentNavigationBackground(context);
        assertEquals(FactoryStyle.CONTROL,centerColor(background,android.R.attr.state_enabled));
        assertEquals(0xff465161,centerColor(background,android.R.attr.state_enabled,android.R.attr.state_hovered));
        assertEquals(FactoryStyle.CONTROL,centerColor(background,-android.R.attr.state_enabled));
        assertEquals(FactoryStyle.PRIMARY,centerColor(FactoryStyle.navigationActionBackground(context),
            android.R.attr.state_enabled));
    }

    @Test public void workingIconFadesWithoutRestartingOnEveryRefreshAndStopsWhenIdle(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            ImageView icon=new ImageView(instrumentation.getTargetContext());
            FactoryStyle.updateAgentNavigationIcon(icon,false);
            assertNull(icon.getAnimation());
            assertEquals(FactoryStyle.TEXT,((PorterDuffColorFilter)icon.getColorFilter()).getColor());
            FactoryStyle.updateAgentNavigationIcon(icon,true);
            assertEquals(FactoryStyle.BLUE,((PorterDuffColorFilter)icon.getColorFilter()).getColor());
            if(ValueAnimator.areAnimatorsEnabled()){
                Animation pulse=icon.getAnimation();
                assertNotNull(pulse);
                assertEquals(700,pulse.getDuration());
                assertEquals(Animation.REVERSE,pulse.getRepeatMode());
                assertEquals(Animation.INFINITE,pulse.getRepeatCount());
                pulse.setStartTime(0);
                Transformation first=new Transformation(),faded=new Transformation();
                pulse.getTransformation(0,first);
                pulse.getTransformation(700,faded);
                assertEquals(1f,first.getAlpha(),.001f);
                assertEquals(.44f,faded.getAlpha(),.001f);
                FactoryStyle.updateAgentNavigationIcon(icon,true);
                assertSame(pulse,icon.getAnimation());
                icon.clearAnimation();
                FactoryStyle.updateAgentNavigationIcon(icon,true);
                assertNotNull(icon.getAnimation());
                assertNotSame(pulse,icon.getAnimation());
            }else assertNull(icon.getAnimation());
            FactoryStyle.updateAgentNavigationIcon(icon,false);
            assertNull(icon.getAnimation());
            assertEquals(FactoryStyle.TEXT,((PorterDuffColorFilter)icon.getColorFilter()).getColor());
        });
    }
}
