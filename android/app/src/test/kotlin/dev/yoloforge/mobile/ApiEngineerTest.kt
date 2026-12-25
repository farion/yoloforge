package dev.yoloforge.mobile

import java.io.BufferedReader
import java.io.IOException
import java.io.InputStreamReader
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.ArrayList
import java.util.concurrent.Callable
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ApiEngineerTest {
    @Test
    fun failedEngineerPromptPreservesTheRequestAndAttachmentsForRetry() {
        val path = "/v1/directs/engineer/prompt"
        val body = JSONObject(
            "{\"request_id\":\"same-request\",\"prompt\":\"continue after exit code: 1\","
                    + "\"selection\":null,\"images\":[],\"files\":[{\"name\":\"note.txt\",\"mime\":\"text/plain\",\"data\":\"dGVzdA==\"}]}"
        )
        val original = body.toString()
        ApiEngineerTest.Server(503, "{\"message\":\"Factory temporarily unavailable\"}", 2)
            .use { server ->
                for (attempt in 0..1) {
                    try {
                        server.api().requestJson(
                            "POST",
                            path,
                            Outbox.requestBody("POST", path, Outbox.wireBody(path, body))
                        )
                        fail("Expected transfer failure")
                    } catch (failure: Api.HttpFailure) {
                        assertEquals(503, failure.status.toLong())
                        assertEquals("Factory temporarily unavailable", failure.message)
                        assertFalse(Outbox.rejected(failure.status))
                    }
                    assertEquals(original, body.toString())
                }
                val requests = server.requests.get(5, TimeUnit.SECONDS)
                assertEquals(2, requests.size.toLong())
                assertEquals(requests.get(0), requests.get(1))
                val sent =
                    JSONObject(requests.get(0).substring(("POST " + path + " HTTP/1.1:").length))
                assertEquals("same-request", sent.getString("request_id"))
                assertEquals(
                    "note.txt",
                    sent.getJSONArray("files").getJSONObject(0).getString("name")
                )

            }
    }

    @Test
    fun openingUsesABodylessPostAndReturnsTheCanonicalDirect() {
        ApiEngineerTest.Server(200, "{\"id\":\"canonical\",\"release_agent\":true}", 1)
            .use { server ->
                val api = server.api()
                val path = "/v1/projects/project/project-engineer"
                val pending = JSONObject().put("request_id", "local-key")
                val direct = api.requestJson(
                    "POST",
                    path,
                    Outbox.requestBody("POST", path, pending)
                ) as JSONObject
                assertEquals("canonical", direct.getString("id"))
                assertEquals(
                    mutableListOf<String>("POST " + path + " HTTP/1.1:"),
                    server.requests.get(5, TimeUnit.SECONDS)
                )
                assertEquals("local-key", pending.getString("request_id"))

            }
    }

    @Test
    fun openingReportsTheFactoryRejectionInsteadOfOnlyHttp400() {
        for (message in arrayOf<String>("Projekt kann nicht geöffnet werden.", "", "not JSON")) {
            ApiEngineerTest.Server(
                400,
                if ("not JSON" == message) message else "{\"message\":\"" + message + "\"}",
                2
            ).use { server ->
                val api = server.api()
                for (route in arrayOf<String>("project-engineer", "release-agent")) {
                    try {
                        api.request("POST", "/v1/projects/project/" + route, null)
                        fail("Expected the Factory rejection")
                    } catch (failure: Api.HttpFailure) {
                        assertEquals(400, failure.status.toLong())
                        assertEquals(
                            if (message.isEmpty() || "not JSON" == message) "Factory HTTP 400" else message,
                            failure.message
                        )
                    }
                }
                assertEquals(2, server.requests.get(5, TimeUnit.SECONDS).size.toLong())

            }
        }
    }

    /** A bounded HTTP fixture, not a Factory service.  */
    private class Server(status: Int, body: String, count: Int) : AutoCloseable {
        val socket: ServerSocket
        val worker: ExecutorService = Executors.newSingleThreadExecutor()
        val requests: Future<MutableList<String>>

        init {
            socket = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"))
            socket.setSoTimeout(5000)
            requests = worker.submit<MutableList<String>>(Callable {
                val received = ArrayList<String>()
                for (i in 0..<count) socket.accept().use { client ->
                    client.setSoTimeout(5000)
                    val input = BufferedReader(
                        InputStreamReader(
                            client.getInputStream(),
                            StandardCharsets.UTF_8
                        )
                    )
                    val start = input.readLine()
                    var line: String?
                    var length = 0
                    while ((input.readLine().also { line = it }) != null && !requireNotNull(line).isEmpty()) {
                        if (requireNotNull(line).lowercase().startsWith("content-length:")) length =
                            requireNotNull(line).substring("content-length:".length).trim { it <= ' ' }.toInt()
                    }
                    val payload = StringBuilder()
                    for (j in 0..<length) payload.append(input.read().toChar())
                    received.add(start + ":" + payload)
                    val bytes = body.toByteArray(StandardCharsets.UTF_8)
                    val output = client.getOutputStream()
                    output.write(
                        (("HTTP/1.1 " + status + " Result\r\nContent-Type: application/json\r\nContent-Length: "
                                + bytes.size + "\r\nConnection: close\r\n\r\n")).toByteArray(
                            StandardCharsets.US_ASCII
                        )
                    )
                    output.write(bytes)
                    output.flush()

                }
                received
            })
        }

        fun api(): Api {
            return Api("http://127.0.0.1:" + socket.getLocalPort(), null)
        }

        override fun close() {
            socket.close()
            worker.shutdownNow()
        }
    }
}

