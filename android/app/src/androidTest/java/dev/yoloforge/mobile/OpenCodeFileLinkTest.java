package dev.yoloforge.mobile;

import android.text.Spanned;
import android.text.style.ClickableSpan;
import android.text.style.URLSpan;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.ArrayList;
import java.util.HashSet;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class OpenCodeFileLinkTest {
    @Test public void answerFileLinkCallsPreviewHandlerWithOriginalTarget() throws Exception {
        var instrumentation=InstrumentationRegistry.getInstrumentation();
        var message=new JSONObject().put("type","assistant").put("text",
            "Die Datei [`Bericht`](docs/new%20report.md#L4) liegt im Worktree. [Website](https://example.com)");
        instrumentation.runOnMainSync(()->{
            var rows=new LinearLayout(instrumentation.getTargetContext());
            var targets=new ArrayList<String>();
            new OpenCodeTranscript(rows,null,new HashSet<>(),null,false,null,targets::add).append(message);
            var text=(TextView)((LinearLayout)rows.getChildAt(0)).getChildAt(0);
            var styled=(Spanned)text.getText();
            var links=styled.getSpans(0,styled.length(),ClickableSpan.class);
            assertEquals(2,links.length);
            var webLinks=styled.getSpans(0,styled.length(),URLSpan.class);
            assertEquals(1,webLinks.length);
            assertEquals("https://example.com",webLinks[0].getURL());
            var fileLink=links[0] instanceof URLSpan?links[1]:links[0];
            assertEquals("Bericht",styled.subSequence(styled.getSpanStart(fileLink),styled.getSpanEnd(fileLink)).toString());
            fileLink.onClick(text);
            assertEquals(java.util.List.of("docs/new%20report.md#L4"),targets);
        });
    }
}
