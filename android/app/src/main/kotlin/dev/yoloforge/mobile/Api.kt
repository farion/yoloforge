package dev.yoloforge.mobile

import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import java.util.UUID
import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONObject

/** Java-interoperable facade; transport and JSON projections have separate responsibilities. */
internal class Api @JvmOverloads @Throws(Exception::class) constructor(
    base: String,
    private val token: String?,
    private val diagnostic: Consumer<String>? = null,
) {
    @JvmField val base = normalize(base)
    private val transport = ApiHttp(this.base, token)
    private val artwork = ApiProjectArtwork()
    private val modelCatalog = ModelCatalog()
    private val sharedDesktopMetadata = SharedDesktopMetadata()

    @Throws(Exception::class)
    fun withoutDiagnostics(): Api = Api(base, token)

    @Throws(Exception::class)
    fun open(path: String): HttpURLConnection = transport.open(path)

    @Throws(Exception::class)
    fun request(method: String, path: String, body: JSONObject?): JSONObject =
        requestJson(method, path, body) as JSONObject

    @Throws(Exception::class)
    fun view(query: JSONObject): ApiView {
        val view = ApiView(readView(query), query)
        view.validate()
        view.snapshot.optJSONArray("projects")?.let { projects ->
            attachPickerArtwork(projects, view.projectPicker) { id -> request("GET", "/v1/projects/$id", null) }
        }
        modelCatalog.attach(view.snapshot, { optionalObject("/v1/model-settings") }, diagnostic)
        return view
    }
    fun invalidateModelCatalog() = modelCatalog.invalidate()

    fun readView(query: JSONObject): JSONObject = sharedDesktopMetadata.read(query) { request ->
        ApiViewPages.read(request) { page -> this.request("POST", VIEW_PATH, page) }
    }

    fun interface ProjectReader {
        @Throws(Exception::class)
        fun read(id: String): JSONObject
    }

    @Throws(Exception::class)
    fun attachPickerArtwork(projects: JSONArray, picker: JSONObject?, reader: ProjectReader) =
        artwork.attach(projects, picker, reader)

    fun interface ViewReader {
        @Throws(Exception::class)
        fun read(query: JSONObject): JSONObject
    }

    @Throws(Exception::class)
    fun optionalObject(path: String): JSONObject? {
        val result = requestJson("GET", path, null)
        return if (result === JSONObject.NULL) null else result as JSONObject
    }

    @Throws(Exception::class)
    fun healthStatus(): Int {
        val status = transport.healthStatus("/v1/health")
        return if (status == 404 || status == 405) transport.healthStatus("/v1/desktop/clients") else status
    }

    @Throws(Exception::class)
    fun array(path: String): JSONArray = requestJson("GET", path, null) as JSONArray

    @Throws(Exception::class)
    fun requestJson(method: String, path: String, body: Any?): Any {
        try {
            val result = transport.exchange(method, path, body)
            validateIntentResponse(method, path, result)
            return result
        } catch (failure: Exception) {
            // Never include credentials, resource IDs, bodies or raw exceptions.
            val route = path.split(Regex("[/?]"), limit = 5)
            val resource = if (route.size > 2 && route[2].matches(Regex("[a-z-]+"))) " /v1/${route[2]}" else ""
            val reason = if (failure is HttpFailure) "HTTP ${failure.status}" else failure.javaClass.simpleName
            diagnostic?.accept("$method$resource · $reason")
            throw failure
        }
    }

    class HttpFailure : Exception {
        @JvmField val status: Int

        constructor(status: Int) : super(
            "Factory HTTP $status" + if (status == 401) ": Anmeldung widerrufen/ungueltig" else "",
        ) {
            this.status = status
        }

        constructor(status: Int, detail: String) : super(detail) {
            this.status = status
        }
    }

    companion object {
        const val PROTOCOL_VERSION = 1
        const val VIEW_PATH = "/v1/desktop/view"
        @JvmField val CLIENT_ID: String = UUID.randomUUID().toString()

        @JvmStatic
        @Throws(Exception::class)
        fun normalize(value: String): String {
            val uri = URI(value.trim())
            val host = uri.host
            val local = host in listOf("127.0.0.1", "localhost", "10.0.2.2")
            if (host == null || uri.userInfo != null || uri.query != null || uri.fragment != null ||
                !(uri.scheme == "https" || local && uri.scheme == "http")
            ) {
                throw Exception("HTTPS-Adresse ohne Zugangsdaten eingeben (HTTP nur fuer lokalen Test)")
            }
            return value.trim().replace(Regex("/+$"), "")
        }

        @JvmStatic
        fun retrySignIn(failure: Exception): Boolean {
            if (failure is HttpFailure) return failure.status in listOf(408, 429) || failure.status in 500..599
            return failure is java.io.IOException && failure !is javax.net.ssl.SSLException
        }

        @JvmStatic
        @Throws(Exception::class)
        fun readView(query: JSONObject, reader: ViewReader): JSONObject = ApiViewPages.read(query, reader)

        @JvmStatic
        fun validateIntentResponse(method: String, path: String, result: Any?) =
            ApiIntentResponses.validate(method, path, result)

        @JvmStatic
        fun missingIntentSettingsRoute(body: String): Boolean {
            return try {
                val error = JSONObject(body)
                error.optString("code") == "not_found" && error.optString("message") == "Route not found"
            } catch (_: org.json.JSONException) {
                false
            }
        }

        @JvmStatic
        @Throws(Exception::class)
        fun read(input: InputStream, maximum: Int): ByteArray = ApiHttp.read(input, maximum)
    }
}
