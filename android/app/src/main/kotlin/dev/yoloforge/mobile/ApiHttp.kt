package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.statement.HttpResponse
import java.io.ByteArrayOutputStream
import java.io.InputStream
import kotlinx.coroutines.runBlocking
import org.json.JSONObject

/** Android's blocking and org.json boundary for the suspend Factory transport. */
internal class ApiHttp(base: String, token: String?, client: HttpClient = androidHttp) {
    private val http =
        FactoryHttp(
            base,
            token,
            FactoryClientIdentity(Api.CLIENT_ID, "android", BuildConfig.VERSION_NAME),
            client,
            { FactoryRoute.internet(base) },
            ProjectEngineer::openRequest,
        )

    suspend fun events(cursor: Long, consume: suspend (HttpResponse) -> Boolean) =
        http.events(cursor, consume)

    fun healthStatus(): Int = runBlocking {
        NavigationLoad.checkActive()
        http.healthStatus()
    }

    fun <T> exchange(
        method: String,
        path: String,
        body: Any?,
        stream: (suspend (HttpResponse, Int?) -> T)? = null,
        decode: (String) -> T,
    ): T = runBlocking {
        NavigationLoad.checkActive()
        val payload = if (body is String) JSONObject.quote(body) else body?.toString()
        val view =
            (body as? JSONObject)
                ?.takeIf { path == Api.VIEW_PATH }
                ?.let {
                    FactoryViewRequest(
                        it.optString("view"),
                        it.opt("direct") as? String,
                        !it.isNull("intent") || !it.isNull("session"),
                    )
                }
        try {
            http.exchange(method, path, payload, view, stream, decode)
        } catch (failure: FactoryHttp.Failure) {
            throw failure.missingChat?.let { Api.MissingChat(it) }
                ?: Api.HttpFailure(failure.status, failure.message)
        }
    }

    companion object {
        internal fun responseLimit(path: String, body: Any?): Int? =
            FactoryHttp.responseLimit(path, (body as? JSONObject)?.optString("view"))

        fun read(input: InputStream, maximum: Int?): ByteArray {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count == -1) return out.toByteArray()
                if (maximum != null && out.size().toLong() + count > maximum)
                    throw Exception("Groessenlimit ueberschritten")
                out.write(buffer, 0, count)
            }
        }
    }
}
