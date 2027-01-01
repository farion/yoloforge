package dev.yoloforge.mobile

import io.ktor.utils.io.ByteChannel
import io.ktor.utils.io.ByteReadChannel
import io.ktor.utils.io.writeByte
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

class SnapshotEventDecoderTest {
    @Test
    fun nativeBatchLimitLeavesRoomForTheStreamingEnvelope() = runBlocking {
        val text = "x".repeat(8 * 1024 * 1024)
        val event =
            """{"sequence":1,"kind":"archive.updated","aggregate_id":"run","payload":{"archive":{"text":"$text"}}}"""
        var length = 0
        val events = stream(archive = { _, json -> length = json.length })
        events.consume(ByteReadChannel("data: $event\r\n\r\n".encodeToByteArray()))
        assertEquals(1L, events.cursor)
        assertEquals(text.length + """{"text":""}""".length, length)
    }

    @Test
    fun limitCountsDecodedCharactersIncludingMultilineSeparators() =
        runBlocking<Unit> {
            val prefix = """{"sequence":42,"x":""""
            val suffix = "\"}"
            val content = "界".repeat(9 * 1024 * 1024 - prefix.length - suffix.length)
            val events = stream()
            events.consume(ByteReadChannel("data: $prefix$content$suffix\n\n".encodeToByteArray()))
            assertEquals(42L, events.cursor)
            val decoder = SnapshotEventDecoder()
            decoder.line("data:$prefix$content$suffix")
            assertFailsWith<IllegalArgumentException> { decoder.line("data:") }
        }

    @Test
    fun supplementaryCharacterNeedsTwoUnitsEvenBeforeLineEnd() = runBlocking {
        val prefix = """data: {"sequence":73,"x":""""
        val suffix = "\"}"
        val padding = "a".repeat(9 * 1024 * 1024 + 6 - prefix.length - suffix.length - 2)
        val events = stream()
        events.consume(ByteReadChannel("$prefix$padding🐳$suffix\r\r".encodeToByteArray()))
        assertEquals(73L, events.cursor)
        assertFailsWith<IllegalArgumentException> {
            events.consume(ByteReadChannel("$prefix${padding}abc🐳".encodeToByteArray()))
        }
        assertEquals(73L, events.cursor)
    }

    @Test
    fun fragmentedLineEndingsPublishOnlyAfterTheBlankLineOnAnOpenStream() = runBlocking {
        for (ending in listOf("\r", "\n", "\r\n")) {
            val ids = mutableListOf<String>()
            val events = stream(statistics = { ids.add(it) })
            val channel = ByteChannel(autoFlush = true)
            val reader = launch(Dispatchers.Unconfined) { events.consume(channel) }
            val frame = """data: {"sequence":1,"kind":"statistics.updated","aggregate_id":"ä界🐳"}"""
            for (byte in (frame + ending).encodeToByteArray()) channel.writeByte(byte)
            assertEquals(0L, events.cursor)
            for (byte in ending.encodeToByteArray()) channel.writeByte(byte)
            assertEquals(listOf("ä界🐳"), ids)
            channel.flushAndClose()
            reader.join()
        }
    }

    @Test
    fun oversizedUnterminatedLineFailsBeforeAnyEventCanBePublished() = runBlocking {
        val events = stream()
        val bytes = ("data: " + "x".repeat(9 * 1024 * 1024 + 1)).encodeToByteArray()
        assertFailsWith<IllegalArgumentException> { events.consume(ByteReadChannel(bytes)) }
        assertEquals(0L, events.cursor)
    }

    @Test
    fun completeEventsArePublishedOnlyAfterBlankLineAndSupportMultilineData() {
        val decoder = SnapshotEventDecoder()
        assertNull(decoder.line(": heartbeat"))
        assertNull(decoder.line("id: 900"))
        assertNull(decoder.line("data: {"))
        assertNull(decoder.line("data:\"sequence\":42}"))
        assertEquals(42L, decoder.line("")?.sequence)
        assertNull(decoder.line(""))
        assertNull(decoder.line("data: {\"sequence\":43}"))
        assertEquals(43L, decoder.line("")?.sequence)
    }

    @Test
    fun unfinishedOrMalformedPayloadIsNeverPublishedAsAValidSequence() = runBlocking {
        val events = stream()
        for (frame in listOf("""{"sequence":""", """{"sequence":3.5}""", """{"other":44}""")) {
            assertFailsWith<IllegalArgumentException> {
                events.consume(ByteReadChannel("data: $frame\n\n".encodeToByteArray()))
            }
        }
        events.consume(ByteReadChannel("data: {\"sequence\":45}\n".encodeToByteArray()))
        assertEquals(0L, events.cursor)
        events.consume(ByteReadChannel("data: {\"sequence\":44}\n\n".encodeToByteArray()))
        assertEquals(44L, events.cursor)
    }

    @Test
    fun fragmentedUtf8AndDynamicFieldsSurviveCrLfAndReplay() = runBlocking {
        val archive = """{"未来":[null,true,{"text":"Grüße 🐳","v":9007199254740993}]}"""
        val received = mutableListOf<String>()
        val events = stream(archive = { id, json -> received.add("$id:$json") })
        val frame =
            "id: 99\r\ndata:{\"sequence\":2,\r\ndata: \"kind\":\"archive.updated\",\"aggregate_id\":\"ä\",\"payload\":{\"archive\":$archive}}\r\n\r\n"
        val channel = ByteChannel(autoFlush = true)
        val reader = launch(Dispatchers.Unconfined) { events.consume(channel) }
        for (byte in (frame + frame).encodeToByteArray()) channel.writeByte(byte)
        channel.flushAndClose()
        reader.join()
        assertEquals(2L, events.cursor)
        assertEquals(listOf("ä:$archive"), received)
    }

    @Test
    fun liveReviewArrivesBeforeRefreshAndRejectsMismatchedRows() = runBlocking {
        val calls = mutableListOf<String>()
        val events =
            SnapshotEventStream(
                0,
                { calls.add("refresh") },
                {},
                {},
                { _, _ -> },
                {},
                { calls.add(it) },
            )
        val review = """{"id":"task","status":"validating","revision":2}"""
        val input =
            listOf(
                    """{"sequence":1,"kind":"ticket.updated","aggregate_id":"task","payload":{"intent":$review}}""",
                    """{"sequence":2,"kind":"ticket.updated","aggregate_id":"other","payload":{"intent":$review}}""",
                    """{"sequence":3,"kind":"ticket.updated","aggregate_id":"task"}""",
                )
                .joinToString("") { "data:$it\n\n" }
        events.consume(ByteReadChannel(input.encodeToByteArray()))
        assertEquals(listOf(review, "refresh", "refresh", "refresh"), calls)
    }

    @Test
    fun onlyNewEventsRouteAndReleaseIdentityMustMatch() = runBlocking {
        val calls = mutableListOf<String>()
        val events =
            stream(
                changed = { calls.add("snapshot") },
                models = { calls.add("models") },
                statistics = { calls.add("stats:$it") },
                release = { calls.add("release:$it") },
            )
        val release = """{"id":"run","extra":[false,null]}"""
        val input =
            listOf(
                    """{"sequence":2,"kind":"models.updated"}""",
                    """{"sequence":1,"kind":"models.updated"}""",
                    """{"sequence":2,"kind":"statistics.updated"}""",
                    """{"sequence":3,"kind":"statistics.updated","aggregate_id":"chat"}""",
                    """{"sequence":4,"kind":"release.started","aggregate_id":"other","payload":{"release":$release}}""",
                    """{"sequence":5,"kind":"release.finished","aggregate_id":"run","payload":{"release":$release}}""",
                    """{"sequence":6,"kind":"future.event","payload":[true]}""",
                )
                .joinToString("") { "data:$it\r\r" }
        events.consume(ByteReadChannel(input.encodeToByteArray()))
        assertEquals(
            listOf(
                "models",
                "snapshot",
                "stats:chat",
                "snapshot",
                "release:$release",
                "snapshot",
                "snapshot",
            ),
            calls,
        )
        assertEquals(6L, events.cursor)
    }

    private fun stream(
        changed: () -> Unit = {},
        models: () -> Unit = {},
        statistics: (String) -> Unit = {},
        archive: (String, String) -> Unit = { _, _ -> },
        release: (String) -> Unit = {},
    ) = SnapshotEventStream(0, changed, models, statistics, archive, release)
}
