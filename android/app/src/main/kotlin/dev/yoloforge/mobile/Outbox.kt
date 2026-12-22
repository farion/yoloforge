package dev.yoloforge.mobile

import org.json.JSONObject

/** Durable immutable request, stable retry identity and receipt-checked clearing. */
internal class Outbox(private val store: RecordStore) {
    @Throws(Exception::class)
    fun prepare(api: Api, path: String, body: JSONObject) =
        prepare(api, "POST", path, body)

    @JvmOverloads
    @Throws(Exception::class)
    fun prepare(
        api: Api,
        method: String,
        path: String,
        body: JSONObject,
        draftPath: String? = null,
        nextIntent: Boolean = false,
        directAction: String? = null,
        initialChatPrompt: String? = null,
    ) = prepare(PendingDelivery(api.base, method, path, body.toString(), draftPath, nextIntent, directAction, initialChatPrompt))

    @Throws(Exception::class)
    fun prepare(request: PendingDelivery) {
        synchronized(Vault::class.java) {
            if (store.get("pending") != null) {
                throw Exception("Ein gespeicherter Auftrag muss zuerst zugestellt werden")
            }
            request.requestId // Validate before persisting, retaining the existing local key.
            store.put("pending", request.toJson())
        }
    }

    @JvmOverloads
    @Throws(Exception::class)
    fun send(api: Api, reconcile: Boolean = false): JSONObject? = send(
        object : OutboxTransport {
            override val endpoint = api.base
            override fun exchange(method: String, path: String, body: Any?): Any =
                api.requestJson(method, path, body)
        },
        reconcile,
    )

    @Throws(Exception::class)
    fun send(transport: OutboxTransport, reconcile: Boolean): JSONObject? {
        val pending = synchronized(Vault::class.java) {
            store.get("pending")?.let(PendingDelivery::fromJson)
        } ?: return null
        if (transport.endpoint != pending.endpoint) throw Exception("Auftrag gehoert zu einer anderen Factory")
        val method = pending.method
        val path = pending.path
        val body = wireBody(path, pending.body())
        try {
            if (reconcile && method == "POST" && path.startsWith("/v1/projects/") && path.endsWith("/releases")) {
                try {
                    val run = (transport.exchange("GET", "$path/${body.getString("request_id")}", null) as JSONObject)
                        .getJSONObject("release")
                    check(body.getString("request_id") == run.optString("id")) { "Unexpected release receipt" }
                    clear(pending, false)
                    return run
                } catch (failure: Api.HttpFailure) {
                    if (failure.status != 404) throw failure
                }
            }
            if (reconcile && method == "DELETE" && path.startsWith("/v1/projects/") && path.contains("/releases/")) {
                val run = (transport.exchange("GET", path, null) as JSONObject).getJSONObject("release")
                check(path == "/v1/projects/${run.getString("project")}/releases/${run.getString("id")}") {
                    "Unexpected release receipt"
                }
                if (run.optBoolean("cancel_requested") || run.optString("status") in listOf("succeeded", "failed", "cancelled")) {
                    clear(pending, false)
                    return run
                }
            }
            val result = transport.exchange(method, path, requestBody(method, path, body))
            OutboxReceipts.validate(method, path, body, result)
            if (path == "/v1/directs" && pending.initialChatPrompt != null && result is JSONObject) {
                val key = sessionDraftKey(pending.endpoint, "/v1/directs/${result.getString("id")}/prompt")
                if (store.get(key) == null) store.put(key, JSONObject().put("prompt", pending.initialChatPrompt))
            }
            clear(pending, false)
            return result as? JSONObject
        } catch (failure: Api.HttpFailure) {
            if (rejected(failure.status)) clear(pending, true)
            throw failure
        }
    }

    private fun clear(sent: PendingDelivery, restoreDraft: Boolean) {
        synchronized(Vault::class.java) {
            val current = store.get("pending")?.let(PendingDelivery::fromJson) ?: return
            if (current.endpoint != sent.endpoint || current.requestId != sent.requestId) return
            if (restoreDraft && sent.path == "/v1/tasks") {
                val body = sent.body()
                val key = "draft:${sent.endpoint}:${body.getString("project_id")}"
                if (store.get(key) == null) store.put(key, body)
            }
            store.put("pending", null)
        }
    }

    companion object {
        @JvmStatic
        fun rejected(status: Int): Boolean = status in 400..499 && status !in listOf(401, 408, 429)

        @JvmStatic
        @Throws(Exception::class)
        fun requestBody(method: String, path: String, body: JSONObject): Any? {
            if (ProjectEngineer.openRequest(method, path)) return null
            return if (ProjectAutomation.mergerRetry(path)) body.getString("request_id") else body
        }

        @JvmStatic
        @Throws(Exception::class)
        fun wireBody(path: String, body: JSONObject): JSONObject {
            val direct = path.startsWith("/v1/directs/") && body.optJSONObject("submission") != null
            if (!direct && path != "/v1/tasks/submit" && path != "/v1/tasks/submit-with-model") return body
            val copy = JSONObject(body.toString())
            val submission = if (direct || path == "/v1/tasks/submit-with-model") copy.optJSONObject("submission") else copy
            copy.remove("request_id")
            submission?.remove("request_id")
            if (submission != null && !submission.has("include_project_knowledge")) {
                submission.put("include_project_knowledge", false)
            }
            return copy
        }
    }
}
