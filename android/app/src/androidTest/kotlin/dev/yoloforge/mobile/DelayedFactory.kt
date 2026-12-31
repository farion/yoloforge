package dev.yoloforge.mobile

import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.charset.StandardCharsets
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.Volatile
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*

/**
 * Instrumentation-only loopback Factory. Tests release individual HTTP replies after probing the
 * UI.
 */
class DelayedFactory : AutoCloseable {
    internal data class Reply(val status: Int, val json: String)

    private val server: ServerSocket = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
    private val workers: ExecutorService = Executors.newCachedThreadPool()
    private val replies: MutableMap<String, DelayedFactory.Reply> =
        ConcurrentHashMap<String, DelayedFactory.Reply>()
    private val gates: MutableMap<String, Gate> = ConcurrentHashMap<String, Gate>()
    private val counts: MutableMap<String, AtomicInteger> =
        ConcurrentHashMap<String, AtomicInteger>()
    private val sockets: MutableSet<Socket> = ConcurrentHashMap.newKeySet<Socket>()
    private val error: AtomicReference<Exception> = AtomicReference<Exception>()

    init {
        reply("GET /v1/health", 200, "{}")
        workers.execute({
            try {
                while (!server.isClosed()) {
                    val socket = server.accept()
                    sockets.add(socket)
                    workers.execute({ respond(socket) })
                }
            } catch (e: Exception) {
                if (!server.isClosed()) error.compareAndSet(null, e)
            }
        })
    }

    fun endpoint(): String {
        return "http://127.0.0.1:" + server.getLocalPort()
    }

    fun reply(route: String?, status: Int, json: String) {
        replies.put(requireNotNull(route), DelayedFactory.Reply(status, json))
    }

    fun count(route: String?): Int {
        val count = counts.get(route)
        return if (count == null) 0 else count.get()
    }

    fun hold(route: String?, status: Int, json: String): Gate {
        val gate = Gate(route, DelayedFactory.Reply(status, json), count(route))
        assertNull("Already holding " + route, gates.putIfAbsent(requireNotNull(route), gate))
        return gate
    }

    inner class Gate
    internal constructor(route: String?, reply: DelayedFactory.Reply?, initialCount: Int) :
        AutoCloseable {
        private val route: String?

        @Volatile internal var reply: DelayedFactory.Reply?
        private val initialCount: Int
        internal val arrived: CountDownLatch = CountDownLatch(1)
        internal val release: CountDownLatch = CountDownLatch(1)

        @Volatile var body: String? = null

        init {
            this.route = route
            this.reply = reply
            this.initialCount = initialCount
        }

        fun await() {
            assertTrue("No request arrived for " + route, arrived.await(7, TimeUnit.SECONDS))
        }

        fun assertSingleRequest() {
            assertEquals(route, (initialCount + 1).toLong(), count(route).toLong())
        }

        fun replyWith(status: Int, json: String) {
            reply = DelayedFactory.Reply(status, json)
        }

        override fun close() {
            release.countDown()
        }
    }

    private fun respond(socket: Socket) {
        try {
            socket.use {
                socket.setSoTimeout(5000)
                val input = BufferedInputStream(socket.getInputStream())
                val first = DelayedFactory.line(input)
                if (first == null) return
                val request = first.split(" ".toRegex(), limit = 3).toTypedArray()
                val route = request[0] + " " + request[1]
                var length = 0
                var header: String?
                while (
                    (DelayedFactory.line(input).also { header = it }) != null &&
                        !requireNotNull(header).isEmpty()
                ) {
                    if (requireNotNull(header).lowercase().startsWith("content-length:"))
                        length = requireNotNull(header).substring(15).trim { it <= ' ' }.toInt()
                }
                val body = String(input.readNBytes(length), StandardCharsets.UTF_8)
                // Navigation metadata shares the endpoint, not the foreground read's gate or
                // counter.
                var scope = route
                if (route == "POST " + Api.VIEW_PATH) {
                    val query = JSONObject(body)
                    if (
                        "metadata" == query.optString("view") &&
                            query.has("navigation_project") &&
                            query.length() == 2
                    )
                        scope = route + "#navigation"
                }
                counts.computeIfAbsent(scope) { key: String? -> AtomicInteger() }.incrementAndGet()
                val gate = gates.remove(scope)
                val reply: DelayedFactory.Reply?
                if (gate != null) {
                    gate.body = body
                    gate.arrived.countDown()
                    if (!gate.release.await(16, TimeUnit.SECONDS))
                        throw IOException("Unreleased response: " + route)
                    reply = gate.reply
                } else reply = replies.getOrDefault(route, DelayedFactory.Reply(404, "{}"))
                var json = requireNotNull(reply).json
                if (route == "POST " + Api.VIEW_PATH && requireNotNull(reply).status == 200) {
                    val value = JSONObject(json)
                    // Existing domain fixtures remain reusable; the wire contract is a
                    // ViewResponse.
                    if (!value.has("snapshot")) {
                        val query = JSONObject(body)
                        val rows = JSONArray()
                        for (ticket in IntentFlow.records(value.optJSONArray("tickets"))) {
                            val fields =
                                ticket
                                    .keys()
                                    .asSequence()
                                    .filter {
                                        it !in
                                            listOf(
                                                "prompt",
                                                "description",
                                                "files",
                                                "images",
                                                "_metadata",
                                            )
                                    }
                                    .toList()
                                    .toTypedArray()
                            rows.put(
                                JSONObject(ticket, fields)
                                    .put("preview", IntentText.prompt(ticket))
                                    .put("has_prompt", IntentText.hasPrompt(ticket))
                            )
                        }
                        val response =
                            JSONObject()
                                .put("snapshot", value)
                                .put("rows", rows)
                                .put("counts", JSONArray())
                                .put("next", JSONObject.NULL)
                                .put("next_sequence", JSONObject.NULL)
                        val flow = IntentFlow(value)
                        val counts = JSONArray()
                        for ((project, intents) in
                            flow.list("tickets").groupBy { it.optString("project_id") }) {
                            val totals = JSONObject().put("project_id", project)
                            for ((index, bucket) in
                                listOf("active", "draft", "archive").withIndex()) {
                                totals.put(bucket, intents.count { flow.bucket(it) == index })
                            }
                            counts.put(totals)
                        }
                        response.put("counts", counts)
                        val directs =
                            flow.list("directs").filter {
                                !it.optBoolean("release_agent") &&
                                    (!query.has("project") ||
                                        it.optString("project_id") == query.optString("project"))
                            }
                        response.put(
                            "direct_counts",
                            JSONObject()
                                .put("active", directs.count { IntentFlow.directOpen(it) })
                                .put("archive", directs.count { !IntentFlow.directOpen(it) }),
                        )
                        if (query.optString("view") == "tasks") {
                            val search = query.optString("q").trim().lowercase()
                            response.put(
                                "rows",
                                JSONArray(
                                    IntentFlow.records(rows).filter {
                                        (!query.has("project") ||
                                            it.optString("project_id") ==
                                                query.optString("project")) &&
                                            flow.bucket(it) ==
                                                listOf("active", "draft", "archive")
                                                    .indexOf(query.optString("bucket", "active")) &&
                                            (IntentText.title(it) + " " + IntentText.preview(it))
                                                .lowercase()
                                                .contains(search)
                                    }
                                ),
                            )
                        }
                        json = response.toString()
                    }
                }
                val bytes = json.toByteArray(StandardCharsets.UTF_8)
                val out = socket.getOutputStream()
                out.write(
                    ("HTTP/1.1 " +
                            requireNotNull(reply).status +
                            " Fixture\r\nContent-Type: application/json\r\nContent-Length: " +
                            bytes.size +
                            "\r\nConnection: close\r\n\r\n")
                        .toByteArray(StandardCharsets.UTF_8)
                )
                out.write(bytes)
                out.flush()
            }
        } catch (e: Exception) {
            if (!server.isClosed()) error.compareAndSet(null, e)
        } finally {
            sockets.remove(socket)
        }
    }

    override fun close() {
        server.close()
        for (socket in sockets) socket.close()
        workers.shutdownNow()
        assertNull("Loopback Factory failed", error.get())
    }

    companion object {
        private fun line(input: BufferedInputStream): String? {
            val out = ByteArrayOutputStream()
            var c: Int
            while ((input.read().also { c = it }) != -1) {
                if (c == '\n'.code) return out.toString(StandardCharsets.UTF_8.name())
                if (c != '\r'.code) out.write(c)
            }
            return null
        }
    }
}
