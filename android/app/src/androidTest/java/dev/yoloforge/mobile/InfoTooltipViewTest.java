package dev.yoloforge.mobile;

import android.graphics.Typeface;
import android.text.Spanned;
import android.text.style.StyleSpan;
import android.widget.TextView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class InfoTooltipViewTest {
    @Test public void headingsAreBoldButOriginalBodyIsNotMarkup(){
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        instrumentation.runOnMainSync(()->{
            var info=new InfoTooltip("Title","**literal**")
                .section("Details","first\n\nlast").section("Status","Ready");
            var view=new TextView(instrumentation.getTargetContext());
            FactoryStyle.infoTooltip(view,info);
            assertEquals(info.plainText(),view.getContentDescription());
            assertNull("Tooltip content is Compose, not a native text tooltip",view.getTooltipText());
            assertTrue(view.isLongClickable());
            var text=(Spanned)FactoryStyle.infoText(info);
            assertEquals(info.plainText(),text.toString());
            var spans=text.getSpans(0,text.length(),StyleSpan.class);
            assertEquals(3,spans.length);
            String[] headings={"Title","Details","Status"};
            for(int i=0;i<spans.length;i++){
                assertEquals(Typeface.BOLD,spans[i].getStyle());
                assertEquals(headings[i],text.subSequence(text.getSpanStart(spans[i]),text.getSpanEnd(spans[i])).toString());
            }
        });
    }
}
