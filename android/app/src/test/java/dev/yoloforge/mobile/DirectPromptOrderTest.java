package dev.yoloforge.mobile;

import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.junit.Test;

import static org.junit.Assert.*;

public final class DirectPromptOrderTest {
    @Test public void lateArchivedPromptMovesBeforeItsReplyWithoutChangingTheArchive()throws Exception{
        var fixture=new JSONArray("""
            [
                {"id":"previous","type":"assistant","time":{"created":10}},
                {"id":"previous-end","type":"idle","time":{"created":20}},
                {"id":"tools","type":"assistant","time":{"created":30}},
                {"id":"reply","type":"assistant","time":{"created":40}},
                {"id":"end","type":"idle","time":{"created":50}},
                {"id":"msg_factory_queue_prompt","type":"user","time":{"created":21.5}},
                {"id":"same-time","type":"assistant","time":{"created":60}},
                {"id":"msg_factory_tied","type":"user","time":{"created":60}},
                {"id":"missing-clock","type":"assistant"},
                {"id":"msg_factory_later","type":"user","time":{"created":70}},
                {"id":"unrelated","type":"assistant","time":{"created":90}},
                {"id":"native","type":"user","time":{"created":80}}
            ]
            """);
        var rows=new ArrayList<ConversationHistory.Message>();
        for(int i=0;i<fixture.length();i++)
            rows.add(new ConversationHistory.Message("direct",fixture.getJSONObject(i),i+1,i+1));

        var displayed=ConversationHistory.placeDirectPrompts(rows);

        assertEquals(List.of(1L,2L,6L,3L,4L,5L,7L,8L,9L,10L,11L,12L),
            displayed.stream().map(ConversationHistory.Message::sequence).toList());
        assertSame(rows.get(5),displayed.get(2));
        assertEquals("msg_factory_queue_prompt",rows.get(5).value().getString("id"));
    }
}
