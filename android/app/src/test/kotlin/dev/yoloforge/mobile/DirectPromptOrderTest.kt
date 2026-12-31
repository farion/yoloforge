package dev.yoloforge.mobile

import java.util.ArrayList
import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class DirectPromptOrderTest {
    @Test
    fun nativePositionsWinOverContradictoryOrMissingClocks() {
        val fixture =
            JSONArray(
                """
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
                
                """
                    .trimIndent()
            )
        val rows = ArrayList<ConversationHistory.Message>()
        for (i in 0..<fixture.length()) rows.add(
            ConversationHistory.Message(
                "direct",
                fixture.getJSONObject(i),
                (i + 1).toLong(),
                (i + 1).toLong(),
            )
        )

        val displayed =
            ConversationHistory.orderedWindow(
                mutableListOf<ArrayList<ConversationHistory.Message>>(rows)
            )

        assertEquals(
            mutableListOf<Long>(1L, 2L, 3L, 4L, 5L, 6L, 7L, 8L, 9L, 10L, 11L, 12L),
            displayed.stream().map { message -> message.sequence }.toList(),
        )
        assertSame(rows.get(5), displayed.get(5))
        assertEquals("msg_factory_queue_prompt", rows.get(5).value.getString("id"))
    }
}
