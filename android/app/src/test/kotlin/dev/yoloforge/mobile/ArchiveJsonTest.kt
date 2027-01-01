package dev.yoloforge.mobile

import java.io.IOException
import java.io.SequenceInputStream
import java.util.Enumeration
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ArchiveJsonTest {
    @Test
    fun streamedHistoryPreservesLargeOutputsAndAttachmentDataAcrossRepeatedOpens() {
        val runtime = Runtime.getRuntime()
        val count = 4000
        val output = "ä".repeat(4096)
        val data = "YWJj".repeat(32768)
        fun used(): Long = runtime.totalMemory() - runtime.freeMemory()
        fun open() {
            val chunks = sequence {
                yield("""{"entries":[""".byteInputStream())
                repeat(count) { i ->
                    val image =
                        if (i % 80 == 0) ""","image":{"mime":"image/png","data":"$data"}""" else ""
                    val comma = if (i == 0) "" else ","
                    yield(
                        """$comma{"sequence":$i,"message":{"id":"m$i","type":"shell","output":"$output"$image}}"""
                            .byteInputStream()
                    )
                }
                yield("]}".byteInputStream())
            }
            val input =
                SequenceInputStream(
                    object : Enumeration<java.io.InputStream> {
                        private val streams = chunks.iterator()

                        override fun hasMoreElements() = streams.hasNext()

                        override fun nextElement() = streams.next()
                    }
                )
            val start = System.nanoTime()
            val document = ArchiveJson.read(input, null) as JSONObject
            val messages = ConversationArchiveTransport.messages("run", document)
            assertEquals(count, messages.size)
            assertEquals(output, messages.last().value.getString("output"))
            assertEquals(data, messages.first().value.getJSONObject("image").getString("data"))
            println("Archive parse ${(System.nanoTime()-start)/1000000} ms, heap ${used()} bytes")
        }
        repeat(5) {
            open()
            System.gc()
            println("After close $it: ${used()} bytes")
        }
    }

    @Test
    fun streamedLimitCountsUtf8BytesAndPartialDocumentsNeverPublish() {
        val text = """{"sequence":9007199254740993,"text":"😀","extra":[true,null,0.5]}"""
        val limit = text.toByteArray().size
        assertThrows(IOException::class.java) {
            ArchiveJson.read(text.byteInputStream(), limit - 1)
        }
        assertThrows(Exception::class.java) {
            ArchiveJson.read(text.dropLast(1).byteInputStream(), null)
        }
        val result = ArchiveJson.read(text.byteInputStream(), limit) as JSONObject
        assertEquals(9007199254740993L, result.getLong("sequence"))
        assertEquals("😀", result.getString("text"))
        assertTrue(result.getJSONArray("extra").isNull(1))
    }
}
