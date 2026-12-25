package dev.yoloforge.mobile

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.concurrent.Callable
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ApiQuestionEncodingTest {
    @Test
    fun yolo720OptionSurvivesActualAndroidHttpAndOutboxAsUtf8() {
        val fixtureText: String
        javaClass.getResourceAsStream("/question-answer-utf8.json").use { input ->
            assertNotNull(input)
            fixtureText = String(requireNotNull(input).readAllBytes(), StandardCharsets.UTF_8)

        }
        for (contentType in arrayOf<String>(
            "application/json",
            "application/json; charset=utf-8"
        )) {
            val fixture = JSONObject(fixtureText)
            val original = fixture.toString()
            ApiQuestionEncodingTest.Server(fixtureText, contentType).use { server ->
                val api = Api("http://127.0.0.1:" + server.socket.getLocalPort(), null)
                val received = api.request(
                    "GET",
                    "/v1/desktop/intents/710d7aed-8103-43d8-bbd9-8997771714ae/context", null
                ) as JSONObject
                val question = received.getJSONObject("question")
                val selection = question.getJSONObject("external").getJSONObject("payload")
                    .getJSONArray("fields").getJSONObject(0).getJSONArray("options")
                    .getJSONObject(0).getString("value")
                assertEquals("Standardlizenz bestätigen", selection)
                assertEquals(
                    "Standardlizenz bestÃ¤tigen",
                    question.getJSONObject("answer").getString("q0")
                )
                val path = "/v1/questions/" + question.getString("id") + "/answer"
                val body = JSONObject().put(
                    "request_id",
                    "69768990-60e4-493f-9738-8ccd327b8433"
                ).put(
                    "answer",
                    JSONObject().put("q0", selection)
                )
                api.requestJson(
                    "POST", path,
                    Outbox.requestBody("POST", path, Outbox.wireBody(path, body))
                )
                val sent = server.answer.get(5, TimeUnit.SECONDS)
                val wire = JSONObject(String(sent, StandardCharsets.UTF_8))
                assertEquals(selection, wire.getJSONObject("answer").getString("q0"))
                assertEquals(original, fixture.toString())
                assertEquals(
                    "Standardlizenz bestÃ¤tigen",
                    question.getJSONObject("answer").getString("q0")
                )

            }
        }
    }

    /** Bounded HTTP fixture only; no Factory service, database or Android UI.  */
    private class Server(fixture: String?, contentType: String?) : AutoCloseable {
        val socket: ServerSocket
        val worker: ExecutorService = Executors.newSingleThreadExecutor()
        val answer: Future<ByteArray>

        init {
            socket = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"))
            socket.setSoTimeout(5000)
            answer = worker.submit<ByteArray>(Callable {
                var answerBytes: ByteArray? = null
                for (i in 0..1) socket.accept().use { connection ->
                    connection.setSoTimeout(5000)
                    val input = connection.getInputStream()
                    val start = ApiQuestionEncodingTest.Server.Companion.line(input)
                    var header: String
                    var length = 0
                    while (!(ApiQuestionEncodingTest.Server.Companion.line(input)
                            .also { header = it }).isEmpty()
                    ) {
                        if (header.lowercase().startsWith("content-length:")) length =
                            header.substring("content-length:".length).trim { it <= ' ' }.toInt()
                    }
                    // Content-Length counts bytes, not decoded characters.
                    val body = input.readNBytes(length)
                    assertEquals(length.toLong(), body.size.toLong())
                    if (i == 1) {
                        assertEquals(
                            "POST /v1/questions/abbd26ad-601f-41ab-b953-f12eef8e097b/answer HTTP/1.1",
                            start
                        )
                        answerBytes = body
                    }
                    val bytes =
                        requireNotNull((if (i == 0) fixture else "{\"ok\":true}")).toByteArray(StandardCharsets.UTF_8)
                    val output = connection.getOutputStream()
                    output.write(
                        (("HTTP/1.1 200 OK\r\nContent-Type: " + contentType
                                + "\r\nContent-Length: " + bytes.size + "\r\nConnection: close\r\n\r\n"))
                            .toByteArray(StandardCharsets.US_ASCII)
                    )
                    output.write(bytes)
                    output.flush()

                }
                answerBytes
            })
        }

        override fun close() {
            socket.close()
            worker.shutdownNow()
        }

        companion object {
            private fun line(input: InputStream): String {
                val bytes = ByteArrayOutputStream()
                var c: Int
                while ((input.read().also { c = it }) != -1) {
                    if (c == '\n'.code) return bytes.toString(StandardCharsets.US_ASCII)
                        .replace("\r", "")
                    bytes.write(c)
                    check(bytes.size() <= 8192) { "HTTP fixture header too long" }
                }
                throw IllegalStateException("Incomplete HTTP fixture header")
            }

        }
    }
}
