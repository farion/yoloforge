package dev.yoloforge.mobile

import com.sun.net.httpserver.Headers
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.Executors

/** In-process HTTP fixture only; no Factory service, database, model or external endpoint. */
internal class ArchiveHttpFixture : AutoCloseable {
    data class Request(val method: String, val body: String, val protocol: String) {
        val headers = Headers()
    }

    private val pool = Executors.newCachedThreadPool()

    private val replies = ConcurrentHashMap<String, ConcurrentLinkedQueue<(HttpExchange) -> Unit>>()
    private val received = ConcurrentHashMap<String, ConcurrentLinkedQueue<Request>>()
    private val server =
        HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
            executor = pool
            createContext("/") { exchange ->
                val path = exchange.requestURI.toString()
                val payload =
                    exchange.requestBody.use {
                        it.readBytes().decodeToString(throwOnInvalidSequence = true)
                    }
                received
                    .computeIfAbsent(path) { ConcurrentLinkedQueue() }
                    .add(
                        Request(exchange.requestMethod, payload, exchange.protocol).also {
                            it.headers.putAll(exchange.requestHeaders)
                        }
                    )
                exchange.use {
                    replies[path]?.poll()?.invoke(it) ?: it.sendResponseHeaders(404, -1)
                }
            }
            start()
        }

    val base = "http://127.0.0.1:${server.address.port}"
    val client = Api(base, "fixture")

    fun reply(
        path: String,
        status: Int = 200,
        json: String,
        contentType: String = "application/json",
        headers: Map<String, String> = emptyMap(),
    ) =
        respond(path) { exchange ->
            exchange.responseHeaders.set("Content-Type", contentType)
            headers.forEach { (key, value) -> exchange.responseHeaders.set(key, value) }
            val bytes = json.toByteArray(Charsets.UTF_8)
            exchange.sendResponseHeaders(status, if (status == 304) -1 else bytes.size.toLong())
            if (status != 304) exchange.responseBody.use { it.write(bytes) }
        }

    fun respond(path: String, handler: (HttpExchange) -> Unit) {
        replies.computeIfAbsent(path) { ConcurrentLinkedQueue() }.add(handler)
    }

    fun requests(path: String): List<Request> = received[path]?.toList().orEmpty()

    fun count(path: String): Int = received[path]?.size ?: 0

    override fun close() {
        server.stop(0)
        pool.shutdownNow()
    }
}
