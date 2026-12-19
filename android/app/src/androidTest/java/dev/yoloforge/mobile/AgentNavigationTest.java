package dev.yoloforge.mobile;

import android.animation.ValueAnimator;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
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
    static int iconColor(ImageView icon){
        // Android's public ColorFilter API exposes rendering, not its stored color.
        // Test the applied tint without relying on hidden framework getters.
        Paint paint=new Paint();
        paint.setColor(Color.WHITE);
        assertNotNull(icon.getColorFilter());
        paint.setColorFilter(icon.getColorFilter());
        Bitmap bitmap=Bitmap.createBitmap(1,1,Bitmap.Config.ARGB_8888);
        new Canvas(bitmap).drawRect(0,0,1,1,paint);
        int color=bitmap.getPixel(0,0);
        bitmap.recycle();
        return color;
    }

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
            assertEquals(FactoryStyle.TEXT,iconColor(icon));
            FactoryStyle.updateAgentNavigationIcon(icon,true);
            assertEquals(FactoryStyle.BLUE,iconColor(icon));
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
                Animation restarted=icon.getAnimation();
                restarted.setStartTime(0);
                restarted.getTransformation(0,new Transformation());
                restarted.cancel();
                assertTrue(restarted.hasEnded());
                FactoryStyle.updateAgentNavigationIcon(icon,true);
                assertNotSame(restarted,icon.getAnimation());
                assertFalse(icon.getAnimation().hasEnded());
            }else assertNull(icon.getAnimation());
            FactoryStyle.updateAgentNavigationIcon(icon,false);
            assertNull(icon.getAnimation());
            assertEquals(FactoryStyle.TEXT,iconColor(icon));
        });
    }
}
