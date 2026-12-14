package dev.yoloforge.mobile;

import android.text.Spanned;
import android.text.style.ClickableSpan;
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
            "Die Datei [`Bericht`](docs/new%20report.md#L4) liegt im Worktree.");
        instrumentation.runOnMainSync(()->{
            var rows=new LinearLayout(instrumentation.getTargetContext());
            var targets=new ArrayList<String>();
            new OpenCodeTranscript(rows,null,new HashSet<>(),null,false,null,targets::add).append(message);
            var text=(TextView)((LinearLayout)rows.getChildAt(0)).getChildAt(0);
            var styled=(Spanned)text.getText();
            var links=styled.getSpans(0,styled.length(),ClickableSpan.class);
            assertEquals(1,links.length);
            assertEquals("Bericht",styled.subSequence(styled.getSpanStart(links[0]),styled.getSpanEnd(links[0])).toString());
            links[0].onClick(text);
            assertEquals(java.util.List.of("docs/new%20report.md#L4"),targets);
        });
    }
}
