package dev.yoloforge.mobile

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue

/** In-process HTTP fixture only; no Factory service, database, model or external endpoint. */
internal class ArchiveHttpFixture : AutoCloseable {
    data class Request(val method: String, val body: String, val protocol: String)

    private data class Reply(val status: Int, val body: String, val contentType: String)

    private val replies = ConcurrentHashMap<String, ConcurrentLinkedQueue<Reply>>()
    private val received = ConcurrentHashMap<String, ConcurrentLinkedQueue<Request>>()
    private val server =
        HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
            createContext("/") { exchange ->
                val path = exchange.requestURI.toString()
                val payload =
                    exchange.requestBody.use {
                        it.readBytes().decodeToString(throwOnInvalidSequence = true)
                    }
                received
                    .computeIfAbsent(path) { ConcurrentLinkedQueue() }
                    .add(Request(exchange.requestMethod, payload, exchange.protocol))
                val (status, body, contentType) =
                    replies[path]?.poll() ?: Reply(404, "{}", "application/json")
                exchange.responseHeaders.set("Content-Type", contentType)
                val bytes = body.toByteArray(Charsets.UTF_8)
                exchange.sendResponseHeaders(status, bytes.size.toLong())
                exchange.responseBody.use { it.write(bytes) }
            }
            start()
        }

    val client = Api("http://127.0.0.1:${server.address.port}", "fixture")

    fun reply(
        path: String,
        status: Int = 200,
        json: String,
        contentType: String = "application/json",
    ) {
        replies
            .computeIfAbsent(path) { ConcurrentLinkedQueue() }
            .add(Reply(status, json, contentType))
    }

    fun requests(path: String): List<Request> = received[path]?.toList().orEmpty()

    fun count(path: String): Int = received[path]?.size ?: 0

    override fun close() {
        server.stop(0)
    }
}
