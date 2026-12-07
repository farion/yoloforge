package dev.yoloforge.mobile;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.HashSet;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class SectionBackgroundTest {
    @Test public void menuArtworkIsPackagedAndCoversOnlyTheViewport(){
        var assets=InstrumentationRegistry.getInstrumentation().getTargetContext().getAssets();
        var background=new SectionBackground();
        var artwork=new HashSet<String>();
        for(var section:MainActivity.Section.values()){
            var drawable=background.drawable(assets,section.artwork);
            if(section==MainActivity.Section.LOG||section==MainActivity.Section.INBOX){
                assertNull(drawable);
                continue;
            }
            assertNotNull(section.name(),drawable);
            artwork.add(section.artwork);
            var bitmap=Bitmap.createBitmap(34,66,Bitmap.Config.ARGB_8888);
            drawable.setBounds(1,1,33,65);
            drawable.draw(new Canvas(bitmap));
            assertEquals(255,Color.alpha(bitmap.getPixel(1,1)));
            assertEquals(255,Color.alpha(bitmap.getPixel(32,64)));
            assertEquals(Color.TRANSPARENT,bitmap.getPixel(0,32));
            assertEquals(Color.TRANSPARENT,bitmap.getPixel(17,0));
        }
        assertEquals(7,artwork.size());
    }
}
