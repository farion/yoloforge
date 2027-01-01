package dev.yoloforge.mobile

import io.ktor.client.statement.HttpResponse
import java.io.InputStream
import java.net.URI
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** Java-interoperable facade; transport and JSON projections have separate responsibilities. */
internal class Api(
    base: String,
    private val token: String?,
    private val diagnostic: ((String) -> Unit)? = null,
) {
    val base = normalize(base)
    private val transport = ApiHttp(this.base, token)
    private val artwork = ApiProjectArtwork()
    private val modelCatalog = ModelCatalog()
    private val sharedDesktopMetadata = SharedDesktopMetadata()

    fun withoutDiagnostics(): Api = Api(base, token)

    fun sameConnection(other: Api): Boolean = base == other.base && token == other.token

    suspend fun events(cursor: Long, consume: suspend (HttpResponse) -> Boolean) =
        transport.events(cursor, consume)

    fun request(method: String, path: String, body: JSONObject?): JSONObject =
        requestJson(method, path, body) as JSONObject

    fun syncCli(project: String, cursor: ULong): SyncCliBatch =
        requestDecoded(
            "GET",
            "/v1/projects/$project/sync-cli?after=$cursor",
            null,
            SyncCliBatch::decode,
        )

    fun view(query: JSONObject): ApiView {
        val view = ApiView(readView(query), query)
        view.validate()
        view.snapshot.optJSONArray("projects")?.let { projects ->
            attachPickerArtwork(projects, view.projectPicker) { id ->
                request("GET", "/v1/projects/$id", null)
            }
        }
        modelCatalog.attach(view.snapshot, ::modelSettings, diagnostic)
        return view
    }

    fun invalidateModelCatalog() = modelCatalog.invalidate()

    fun readView(query: JSONObject): JSONObject =
        sharedDesktopMetadata.read(query) { request -> this.request("POST", VIEW_PATH, request) }

    fun interface ProjectReader {
        fun read(id: String): JSONObject
    }

    fun attachPickerArtwork(projects: JSONArray, picker: JSONObject?, reader: ProjectReader) =
        artwork.attach(projects, picker, reader)

    fun interface ViewReader {
        fun read(query: JSONObject): JSONObject
    }

    fun optionalObject(path: String): JSONObject? {
        val result = requestJson("GET", path, null)
        return if (result === JSONObject.NULL) null else result as JSONObject
    }

    fun healthStatus(): Int = transport.healthStatus()

    fun array(path: String): JSONArray = requestJson("GET", path, null) as JSONArray

    fun modelSettings(): FactoryModelSettings? =
        requestDecoded("GET", "/v1/model-settings", null, FactoryModelSettings::decode)

    fun statistics(path: String): StatisticsData =
        requestDecoded("GET", path, null, StatisticsData::decode)

    fun requestJson(method: String, path: String, body: Any?): Any =
        requestDecoded(
            method,
            path,
            body,
            { JSONTokener(it).nextValue() },
            if (
                method == "GET" &&
                    (path.contains("/archive/") ||
                        path.contains("/subagents/") ||
                        path.endsWith("/context?complete=true") ||
                        path.endsWith("/excerpt"))
            )
                ArchiveJson::read
            else null,
        )

    private fun <T> requestDecoded(
        method: String,
        path: String,
        body: Any?,
        decode: (String) -> T,
        stream: (suspend (HttpResponse, Int?) -> T)? = null,
    ): T {
        try {
            val result = transport.exchange(method, path, body, stream, decode)
            validateIntentResponse(method, path, result)
            return result
        } catch (failure: Exception) {
            // Never include credentials, resource IDs, bodies or raw exceptions.
            val route = path.split(Regex("[/?]"), limit = 5)
            val resource =
                if (route.size > 2 && route[2].matches(Regex("[a-z-]+"))) " /v1/${route[2]}" else ""
            val reason =
                if (failure is HttpFailure) "HTTP ${failure.status}"
                else failure.javaClass.simpleName
            diagnostic?.invoke("$method$resource · $reason")
            throw failure
        }
    }

    class MissingChat(val id: String) : HttpFailure(404)

    open class HttpFailure : Exception {
        val status: Int

        constructor(status: Int) : this(status, FactoryHttp.statusMessage(status))

        constructor(status: Int, detail: String) : super(detail) {
            this.status = status
        }
    }

    companion object {
        const val PROTOCOL_VERSION = FactoryHttp.PROTOCOL_VERSION
        const val VIEW_PATH = FactoryHttp.VIEW_PATH
        val CLIENT_ID: String = UUID.randomUUID().toString()

        fun normalize(value: String): String {
            val uri = URI(value.trim())
            val host = uri.host
            val local = host in listOf("127.0.0.1", "localhost", "10.0.2.2")
            if (
                host == null ||
                    uri.userInfo != null ||
                    uri.query != null ||
                    uri.fragment != null ||
                    !(uri.scheme == "https" || local && uri.scheme == "http")
            ) {
                throw Exception(
                    "HTTPS-Adresse ohne Zugangsdaten eingeben (HTTP nur fuer lokalen Test)"
                )
            }
            return value.trim().replace(Regex("/+$"), "")
        }

        fun retrySignIn(failure: Exception): Boolean {
            if (failure is HttpFailure) return FactoryHttp.retrySignInStatus(failure.status)
            return failure is java.io.IOException &&
                generateSequence<Throwable>(failure) { it.cause }
                    .none {
                        it is javax.net.ssl.SSLException ||
                            it is java.security.cert.CertificateException
                    }
        }

        fun readView(query: JSONObject, reader: ViewReader): JSONObject = reader.read(query)

        fun validateIntentResponse(method: String, path: String, result: Any?) =
            ApiIntentResponses.validate(method, path, result)

        fun read(input: InputStream, maximum: Int): ByteArray = ApiHttp.read(input, maximum)
    }
}
