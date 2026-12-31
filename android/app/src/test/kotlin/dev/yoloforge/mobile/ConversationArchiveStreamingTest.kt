package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConversationArchiveStreamingTest {
    private fun archive(sequence: Long, text: String) =
        JSONObject()
            .put("next_after", sequence)
            .put("latest_sequence", sequence)
            .put("next_before", 0)
            .put("positions", JSONObject().put(sequence.toString(), 1))
            .put(
                "entries",
                JSONArray()
                    .put(
                        JSONObject()
                            .put("sequence", sequence)
                            .put("sample_revision", sequence)
                            .put(
                                "message",
                                JSONObject()
                                    .put("id", "answer")
                                    .put("type", "assistant")
                                    .put("text", text),
                            )
                    ),
            )

    @Test
    fun everyCharacterUpdatesTheCachedConversationWithoutAnotherRequest() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/commands/run/archive/window?conversation=true"
            http.reply(path, json = archive(1, "H").toString())
            val reader = ConversationArchiveReader()
            reader.read(http.client, listOf("run"), false, "")
            for ((index, text) in listOf("Ha", "Hal", "Hall", "Hallo ✓").withIndex()) {
                reader.push("run", archive(index + 2L, text))
                val page = requireNotNull(reader.cached())
                assertEquals(1, page.messages.size)
                assertEquals(text, page.messages[0].value.getString("text"))
                assertEquals(1, http.count(path))
            }
            reader.push("unrelated", archive(99, "not this conversation"))
            reader.push("run", archive(1, "H")) // A replay cannot regress the live prefix.
            assertEquals("Hallo ✓", reader.cached()!!.messages[0].value.getString("text"))
            assertEquals(1, http.count(path))
        }
    }

    @Test
    fun aLateInitialDocumentDoesNotReplaceNewerStreamedText() {
        ArchiveHttpFixture().use { http ->
            val reader = ConversationArchiveReader(unified = true)
            reader.document(
                http.client,
                listOf("run"),
                JSONObject().put("run", archive(1, "H")),
                emptyList(),
            )
            reader.push("run", archive(5, "Hallo"))
            val page =
                reader.document(
                    http.client,
                    listOf("run"),
                    JSONObject().put("run", archive(1, "H")),
                    emptyList(),
                )
            assertEquals(1, page.messages.size)
            assertEquals("Hallo", page.messages[0].value.getString("text"))
        }
    }
}
