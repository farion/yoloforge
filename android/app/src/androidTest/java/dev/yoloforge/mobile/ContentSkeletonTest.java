package dev.yoloforge.mobile;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class ContentSkeletonTest {
    private static int segments(Bitmap bitmap,float density,int width,int y){
        boolean previous=false;
        int count=0;
        for(int x=Math.round(17*density);x<Math.round((width-17)*density);x++){
            int pixel=bitmap.getPixel(x,Math.round(y*density));
            boolean filled=Color.alpha(pixel)>0&&pixel!=FactoryStyle.CELL;
            if(filled&&!previous)count++;
            previous=filled;
        }
        return count;
    }

    @Test public void intentCardsHaveOneTopPillAndFiveBottomRightIcons(){
        assertCard(ContentSkeleton.Kind.INTENTS,1,5);
    }

    @Test public void chatCardsHaveTwoTopPillsAndNoBottomStatusElement(){
        assertCard(ContentSkeleton.Kind.CHATS,2,0);
    }

    private void assertCard(ContentSkeleton.Kind kind,int pills,int icons){
        InstrumentationRegistry.getInstrumentation().runOnMainSync(()->{
            var context=InstrumentationRegistry.getInstrumentation().getTargetContext();
            float density=context.getResources().getDisplayMetrics().density;
            for(int width:new int[]{96,240,900}){
                ContentSkeleton skeleton=new ContentSkeleton(context,kind);
                int pixels=Math.round(width*density),height=Math.round(116*density);
                skeleton.layout(0,0,pixels,height);
                Bitmap bitmap=Bitmap.createBitmap(pixels,height,Bitmap.Config.ARGB_8888);
                try{
                    skeleton.draw(new Canvas(bitmap));
                    assertEquals("top pills at width "+width,pills,segments(bitmap,density,width,43));
                    assertEquals("footer icons at width "+width,icons,segments(bitmap,density,width,100));
                    // The title and subtitle remain thin, with clear space below them on the left.
                    assertEquals(FactoryStyle.CELL,bitmap.getPixel(Math.round(24*density),Math.round(98*density)));
                    assertFalse(skeleton.isClickable());
                }finally{bitmap.recycle();}
            }
        });
    }
}
