package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Durable immutable request, stable retry identity and receipt-checked clearing. */
internal class Outbox(private val store: RecordStore) {
    fun prepare(api: Api, path: String, body: JSONObject) = prepare(api, "POST", path, body)

    fun prepare(
        api: Api,
        method: String,
        path: String,
        body: JSONObject,
        draftPath: String? = null,
        nextIntent: Boolean = false,
        directAction: String? = null,
        initialChatPrompt: String? = null,
    ) =
        prepare(
            PendingDelivery(
                api.base,
                method,
                path,
                body.toString(),
                draftPath,
                nextIntent,
                directAction,
                initialChatPrompt,
            )
        )

    fun prepare(request: PendingDelivery) {
        val saved = request.toJson()
        PendingDelivery.requestId(saved)
        synchronized(Vault::class.java) {
            val current = store.get("pending")
            if (current == null) store.put("pending", saved)
            else {
                check(canEnqueue(current, request.endpoint, request.method, request.path)) {
                    "Ein gespeicherter Auftrag muss zuerst zugestellt werden"
                }
                val following = current.optJSONArray("following") ?: JSONArray()
                following.put(saved)
                store.put("pending", current.put("following", following))
            }
        }
    }

    fun send(api: Api, reconcile: Boolean = false, expectedRequest: String? = null): JSONObject? =
        send(
            object : OutboxTransport {
                override val endpoint = api.base

                override fun exchange(method: String, path: String, body: Any?): Any =
                    api.requestJson(method, path, body)
            },
            reconcile,
            expectedRequest,
        )

    fun send(
        transport: OutboxTransport,
        reconcile: Boolean,
        expectedRequest: String? = null,
    ): JSONObject? {
        val pending =
            synchronized(Vault::class.java) { store.get("pending")?.let(PendingDelivery::fromJson) }
        if (pending == null) {
            check(expectedRequest == null) { "Outbox request changed" }
            return null
        }
        val savedBody = pending.body()
        val requestId = savedBody.getString("request_id")
        check(expectedRequest == null || requestId == expectedRequest) { "Outbox request changed" }
        if (transport.endpoint != pending.endpoint)
            throw Exception("Auftrag gehoert zu einer anderen Factory")
        val method = pending.method
        val path = pending.path
        val body = wireBody(path, savedBody)
        try {
            if (
                reconcile &&
                    method == "POST" &&
                    path.startsWith("/v1/projects/") &&
                    path.endsWith("/releases")
            ) {
                try {
                    val run =
                        (transport.exchange("GET", "$path/${body.getString("request_id")}", null)
                                as JSONObject)
                            .getJSONObject("release")
                    check(body.getString("request_id") == run.optString("id")) {
                        "Unexpected release receipt"
                    }
                    clear(pending, requestId, false)
                    return run
                } catch (failure: Api.HttpFailure) {
                    if (failure.status != 404) throw failure
                }
            }
            if (
                reconcile &&
                    method == "DELETE" &&
                    path.startsWith("/v1/projects/") &&
                    path.contains("/releases/")
            ) {
                val run =
                    (transport.exchange("GET", path, null) as JSONObject).getJSONObject("release")
                check(
                    path ==
                        "/v1/projects/${run.getString("project")}/releases/${run.getString("id")}"
                ) {
                    "Unexpected release receipt"
                }
                if (
                    run.optBoolean("cancel_requested") ||
                        run.optString("status") in listOf("succeeded", "failed", "cancelled")
                ) {
                    clear(pending, requestId, false)
                    return run
                }
            }
            val result = transport.exchange(method, path, requestBody(method, path, body))
            OutboxReceipts.validate(method, path, body, result)
            if (
                path == "/v1/directs" && pending.initialChatPrompt != null && result is JSONObject
            ) {
                val key =
                    sessionDraftKey(
                        pending.endpoint,
                        "/v1/directs/${result.getString("id")}/prompt",
                    )
                if (store.get(key) == null)
                    store.put(key, JSONObject().put("prompt", pending.initialChatPrompt))
            }
            clear(pending, requestId, false)
            return result as? JSONObject
        } catch (failure: Api.HttpFailure) {
            if (rejected(failure.status)) clear(pending, requestId, true)
            throw failure
        }
    }

    private fun clear(sent: PendingDelivery, requestId: String, restoreDraft: Boolean) {
        synchronized(Vault::class.java) {
            val record = store.get("pending") ?: return
            if (
                record.getString("base") != sent.endpoint ||
                    PendingDelivery.requestId(record) != requestId
            )
                return
            if (restoreDraft && sent.path == "/v1/tasks") {
                val body = sent.body()
                val key = "draft:${sent.endpoint}:${body.getString("project_id")}"
                if (store.get(key) == null) store.put(key, body)
            }
            if (restoreDraft && sent.draftPath?.startsWith("/v1/directs/") == true) {
                val key = sessionDraftKey(sent.endpoint, sent.draftPath)
                if (store.get(key) == null) store.put(key, sent.body())
            }
            val following = record.optJSONArray("following") ?: JSONArray()
            val next = following.optJSONObject(0)
            if (next != null) {
                val remaining = JSONArray()
                for (i in 1 until following.length()) remaining.put(following.getJSONObject(i))
                if (remaining.length() > 0) next.put("following", remaining)
            }
            store.put("pending", next)
        }
    }

    companion object {
        fun entries(current: JSONObject?): List<JSONObject> = buildList {
            if (current != null) {
                add(current)
                val following = current.optJSONArray("following")
                if (following != null)
                    for (i in 0 until following.length()) add(following.getJSONObject(i))
            }
        }

        fun canEnqueue(
            current: JSONObject?,
            endpoint: String,
            method: String,
            path: String,
        ): Boolean =
            current == null ||
                current.optString("base") == endpoint &&
                    (method == "POST" &&
                        (path.startsWith("/v1/directs/") && path.endsWith("/prompt") ||
                            path.endsWith("/queued-prompt")) ||
                        method == "DELETE" &&
                            path.startsWith("/v1/tasks/") &&
                            path.endsWith("/inactive") &&
                            entries(current).none { it.optString("path") == path })

        fun rejected(status: Int): Boolean = status in 400..499 && status !in listOf(401, 408, 429)

        fun requestBody(method: String, path: String, body: JSONObject): Any? {
            if (ProjectEngineer.openRequest(method, path)) return null
            return if (ProjectAutomation.mergerRetry(path)) body.getString("request_id") else body
        }

        fun wireBody(path: String, body: JSONObject): JSONObject {
            val direct = path.startsWith("/v1/directs/") && body.optJSONObject("submission") != null
            if (!direct && path != "/v1/tasks/submit" && path != "/v1/tasks/submit-with-model")
                return body
            // Only the envelope and submission change; attachments can be large.
            val copy = body.shallowCopy()
            val submission =
                if (direct || path == "/v1/tasks/submit-with-model")
                    body.optJSONObject("submission")?.shallowCopy()?.also {
                        copy.put("submission", it)
                    }
                else copy
            copy.remove("request_id")
            submission?.remove("request_id")
            if (submission != null && !submission.has("include_project_knowledge")) {
                submission.put("include_project_knowledge", false)
            }
            return copy
        }
    }
}
