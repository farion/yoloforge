package dev.yoloforge.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.BufferedReader
import java.io.EOFException
import java.io.InputStreamReader
import java.net.ServerSocket
import java.nio.charset.StandardCharsets
import java.util.ArrayList
import java.util.Collections
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ContractDeliveryTest : ContractFixture() {
    @Test
    fun testLostReplyRetainsExactRequestAndRestartReplaysIt() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        vault.put("pending", null)
        ServerSocket(0).use { server ->
            val bodies = Collections.synchronizedList<String>(ArrayList<String>())
            val executor = Executors.newSingleThreadExecutor()
            val responder =
                executor.submit({
                    try {
                        for (i in 0..1) server.accept().use { socket ->
                            socket.setSoTimeout(10000)
                            val input =
                                BufferedReader(
                                    InputStreamReader(
                                        socket.getInputStream(),
                                        StandardCharsets.UTF_8,
                                    )
                                )
                            val first = input.readLine()
                            assertTrue(first.startsWith("POST /v1/tasks "))
                            var length = 0
                            var line: String?
                            while (!(input.readLine().also { line = it }).isEmpty()) if (
                                requireNotNull(line).lowercase().startsWith("content-length:")
                            )
                                length =
                                    requireNotNull(line).substring(15).trim { it <= ' ' }.toInt()
                            val chars = CharArray(length)
                            var offset = 0
                            while (offset < length) {
                                val n = input.read(chars, offset, length - offset)
                                if (n < 0) throw EOFException()
                                offset += n
                            }
                            bodies.add(String(chars))
                            if (i == 1) {
                                val receipt =
                                    "{\"status\":\"backlog\"}".toByteArray(StandardCharsets.UTF_8)
                                socket
                                    .getOutputStream()
                                    .write(
                                        ("HTTP/1.1 200 OK\r\nContent-Length: " +
                                                receipt.size +
                                                "\r\nConnection: close\r\n\r\n")
                                            .toByteArray(StandardCharsets.UTF_8)
                                    )
                                socket.getOutputStream().write(receipt)
                                socket.getOutputStream().flush()
                            }
                        }
                    } catch (error: Exception) {
                        throw RuntimeException(error)
                    }
                })
            val api = Api("http://127.0.0.1:" + server.getLocalPort(), "fixture-token")
            val body =
                JSONObject()
                    .put("request_id", UUID.randomUUID().toString())
                    .put("prompt", "Preserve exactly")
            Outbox(vault).prepare(api, "/v1/tasks", body)
            try {
                Outbox(vault).send(api)
            } catch (expected: Exception) {}
            if (vault.get("pending") != null) {
                assertEquals(
                    body.toString(),
                    requireNotNull(
                            Vault(requireNotNull(getInstrumentation()).getTargetContext())
                                .get("pending")
                        )
                        .getJSONObject("body")
                        .toString(),
                )
                Outbox(Vault(requireNotNull(getInstrumentation()).getTargetContext())).send(api)
            }
            responder.get(20, TimeUnit.SECONDS)
            executor.shutdownNow()
            assertNull(vault.get("pending"))
            assertEquals(2, bodies.size.toLong())
            assertEquals(bodies.get(0), bodies.get(1))
        }
    }

    @Test
    fun testOutboxCannotRetargetAnotherFactory() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        vault.put("pending", null)
        val body = JSONObject().put("request_id", UUID.randomUUID().toString())
        Outbox(vault).prepare(Api("https://first.example", "token"), "/v1/tasks", body)
        try {
            Outbox(vault).send(Api("https://second.example", "token"))
            fail("Retargeted immutable request")
        } catch (expected: Exception) {}
        assertEquals(
            "https://first.example",
            requireNotNull(vault.get("pending")).getString("base"),
        )
        vault.put("pending", null)
    }

    @Test
    fun incompatibleActionAndEditAdmissionsKeepTheExactPendingDelivery() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        val previous = vault.get("pending")
        try {
            DelayedFactory().use { factory ->
                val api = Api(factory.endpoint(), "fixture-token")
                for (suffix in mutableListOf<String>("action", "edit")) {
                    vault.put("pending", null)
                    val path = "/v1/tasks/intent/" + suffix
                    val body =
                        JSONObject()
                            .put("request_id", UUID.randomUUID().toString())
                            .put("expected_revision", 7)
                            .put("action", "requeue")
                    val unknown = JSONObject().put("status", "future_state")
                    val receipt =
                        if (suffix == "edit")
                            JSONObject()
                                .put("ticket", unknown)
                                .put("edit_token", body.getString("request_id"))
                        else unknown
                    factory.reply("POST " + path, 200, receipt.toString())
                    Outbox(vault).prepare(api, path, body)
                    try {
                        Outbox(vault).send(api)
                        fail("Unknown admission state accepted")
                    } catch (expected: IntentFlow.IncompatibleServer) {
                        assertTrue(
                            requireNotNull(expected.message).contains(IntentState.CAPABILITY)
                        )
                    }
                    assertEquals(path, requireNotNull(vault.get("pending")).getString("path"))
                    assertEquals(
                        body.toString(),
                        requireNotNull(vault.get("pending")).getJSONObject("body").toString(),
                    )
                }
            }
        } finally {
            vault.put("pending", previous)
        }
    }

    @Test
    fun testReleaseReconciliationReadsTheExactRunWithoutPostingAgain() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        vault.put("pending", null)
        try {
            ServerSocket(0).use { server ->
                val id = UUID.randomUUID().toString()
                val path = "/v1/projects/project/releases"
                val executor = Executors.newSingleThreadExecutor()
                try {
                    val response =
                        executor.submit({
                            try {
                                server.accept().use { socket ->
                                    socket.setSoTimeout(10000)
                                    val input =
                                        BufferedReader(
                                            InputStreamReader(
                                                socket.getInputStream(),
                                                StandardCharsets.UTF_8,
                                            )
                                        )
                                    assertTrue(
                                        input.readLine().startsWith("GET " + path + "/" + id + " ")
                                    )
                                    while (!input.readLine().isEmpty()) {}
                                    val body =
                                        "{\"release\":{\"id\":\"" +
                                            id +
                                            "\",\"status\":\"succeeded\"}}"
                                    socket
                                        .getOutputStream()
                                        .write(
                                            ("HTTP/1.1 200 OK\r\nContent-Length: " +
                                                    body.length +
                                                    "\r\nConnection: close\r\n\r\n" +
                                                    body)
                                                .toByteArray(StandardCharsets.UTF_8)
                                        )
                                }
                            } catch (error: Exception) {
                                throw RuntimeException(error)
                            }
                        })
                    val api = Api("http://127.0.0.1:" + server.getLocalPort(), "fixture-token")
                    val outbox = Outbox(vault)
                    outbox.prepare(api, path, JSONObject().put("request_id", id))
                    assertEquals(id, requireNotNull(outbox.send(api, true)).getString("id"))
                    response.get(20, TimeUnit.SECONDS)
                    assertNull(vault.get("pending"))
                } finally {
                    executor.shutdownNow()
                }
            }
        } finally {
            vault.put("pending", null)
        }
    }

    @Test
    fun testReleaseCancellationReconciliationDoesNotCancelCompletedRunAgain() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        vault.put("pending", null)
        try {
            ServerSocket(0).use { server ->
                val id = UUID.randomUUID().toString()
                val path = "/v1/projects/project/releases/" + id
                val executor = Executors.newSingleThreadExecutor()
                try {
                    val response =
                        executor.submit({
                            try {
                                server.accept().use { socket ->
                                    socket.setSoTimeout(10000)
                                    val input =
                                        BufferedReader(
                                            InputStreamReader(
                                                socket.getInputStream(),
                                                StandardCharsets.UTF_8,
                                            )
                                        )
                                    assertTrue(input.readLine().startsWith("GET " + path + " "))
                                    while (!input.readLine().isEmpty()) {}
                                    val body =
                                        "{\"release\":{\"project\":\"project\",\"id\":\"" +
                                            id +
                                            "\",\"status\":\"succeeded\"}}"
                                    socket
                                        .getOutputStream()
                                        .write(
                                            ("HTTP/1.1 200 OK\r\nContent-Length: " +
                                                    body.length +
                                                    "\r\nConnection: close\r\n\r\n" +
                                                    body)
                                                .toByteArray(StandardCharsets.UTF_8)
                                        )
                                    server
                                        .close() // A second request would make reconciliation fail.
                                }
                            } catch (error: Exception) {
                                throw RuntimeException(error)
                            }
                        })
                    val api = Api("http://127.0.0.1:" + server.getLocalPort(), "fixture-token")
                    val outbox = Outbox(vault)
                    outbox.prepare(
                        api,
                        "DELETE",
                        path,
                        JSONObject().put("request_id", UUID.randomUUID().toString()),
                    )
                    assertEquals(
                        "succeeded",
                        requireNotNull(outbox.send(api, true)).getString("status"),
                    )
                    response.get(20, TimeUnit.SECONDS)
                    assertNull(vault.get("pending"))
                } finally {
                    executor.shutdownNow()
                }
            }
        } finally {
            vault.put("pending", null)
        }
    }

    @Test
    fun testRejectedPromptRestoresEncryptedDraftAndFixedSession() {
        val vault = Vault(requireNotNull(getInstrumentation()).getTargetContext())
        vault.put("pending", null)
        ServerSocket(0).use { server ->
            val executor = Executors.newSingleThreadExecutor()
            val responder =
                executor.submit({
                    try {
                        server.accept().use { socket ->
                            socket.setSoTimeout(10000)
                            val input =
                                BufferedReader(
                                    InputStreamReader(
                                        socket.getInputStream(),
                                        StandardCharsets.UTF_8,
                                    )
                                )
                            var line: String?
                            var length = 0
                            while (!(input.readLine().also { line = it }).isEmpty()) if (
                                requireNotNull(line).lowercase().startsWith("content-length:")
                            )
                                length =
                                    requireNotNull(line).substring(15).trim { it <= ' ' }.toInt()
                            for (i in 0..<length) if (input.read() < 0) throw EOFException()
                            socket
                                .getOutputStream()
                                .write(
                                    "HTTP/1.1 422 Unprocessable Content\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                                        .toByteArray(StandardCharsets.UTF_8)
                                )
                            socket.getOutputStream().flush()
                        }
                    } catch (error: Exception) {
                        throw RuntimeException(error)
                    }
                })
            try {
                val api = Api("http://127.0.0.1:" + server.getLocalPort(), "fixture-token")
                val body =
                    JSONObject()
                        .put("request_id", UUID.randomUUID().toString())
                        .put("project_id", "project")
                        .put("prompt", "Keep this draft")
                        .put("requested_session", "fixed-session")
                Outbox(vault).prepare(api, "/v1/tasks", body)
                try {
                    Outbox(vault).send(api)
                    fail("Expected rejection")
                } catch (expected: Api.HttpFailure) {
                    assertEquals(422, expected.status.toLong())
                }
                responder.get(20, TimeUnit.SECONDS)
                assertNull(vault.get("pending"))
                val key = "draft:" + api.base + ":project"
                val draft =
                    requireNotNull(
                        Vault(requireNotNull(getInstrumentation()).getTargetContext()).get(key)
                    )
                assertEquals("Keep this draft", draft.getString("prompt"))
                assertEquals("fixed-session", draft.getString("requested_session"))
                vault.put(key, null)
            } finally {
                executor.shutdownNow()
            }
        }
    }
}
