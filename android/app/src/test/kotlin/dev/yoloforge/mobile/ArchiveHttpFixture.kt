package dev.yoloforge.mobile

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger

/** In-process HTTP fixture only; no Factory service, database, model or external endpoint. */
internal class ArchiveHttpFixture : AutoCloseable {
    private val replies = ConcurrentHashMap<String, ConcurrentLinkedQueue<Pair<Int, String>>>()
    private val counts = ConcurrentHashMap<String, AtomicInteger>()
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
        createContext("/") { exchange ->
            val path = exchange.requestURI.toString()
            counts.computeIfAbsent(path) { AtomicInteger() }.incrementAndGet()
            val (status, body) = replies[path]?.poll() ?: (404 to "{}")
            exchange.requestBody.close()
            val bytes = body.toByteArray(Charsets.UTF_8)
            exchange.sendResponseHeaders(status, bytes.size.toLong())
            exchange.responseBody.use { it.write(bytes) }
        }
        start()
    }

    val client = Api("http://127.0.0.1:${server.address.port}", "fixture")

    fun reply(path: String, status: Int = 200, json: String) {
        replies.computeIfAbsent(path) { ConcurrentLinkedQueue() }.add(status to json)
    }

    fun count(path: String): Int = counts[path]?.get() ?: 0
    override fun close() { server.stop(0) }
}
