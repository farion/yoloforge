package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class OutboxRepositoryTest {
    private val endpoint = "https://factory.example"

    private fun MemoryRecords.pendingId() =
        requireNotNull(get("pending")).getJSONObject("body").getString("request_id")

    @Test
    fun missingRequestIdentityCannotReplaceOrJoinTheQueue() {
        val store = MemoryRecords()
        val outbox = Outbox(store)
        val missing = pending().copy(bodyJson = "{}")
        assertThrows(org.json.JSONException::class.java) { outbox.prepare(missing) }
        assertNull(store.get("pending"))
        outbox.prepare(pending())
        assertThrows(org.json.JSONException::class.java) { outbox.prepare(missing) }
        assertEquals("once", store.pendingId())
        assertFalse(requireNotNull(store.get("pending")).has("following"))
    }

    @Test
    fun initialChatPromptSurvivesRetryAndBecomesAnEditableDraftNotAWireField() {
        val store = MemoryRecords()
        val prompt = "Fix the cause\n\nfull log"
        val body = JSONObject().put("request_id", "fix-chat").put("project_id", "project")
        val request =
            PendingDelivery(
                endpoint,
                "POST",
                "/v1/directs",
                body.toString(),
                initialChatPrompt = prompt,
            )
        Outbox(store).prepare(request)
        assertEquals(request, PendingDelivery.fromJson(requireNotNull(store.get("pending"))))
        var attempts = 0
        val network = transport { _, path, sent ->
            assertEquals("/v1/directs", path)
            assertEquals(2, (sent as JSONObject).length())
            if (attempts++ == 0) throw IOException("response lost")
            JSONObject().put("id", "created-chat").put("project_id", "project")
        }
        assertThrows(IOException::class.java) { Outbox(store).send(network, false) }
        assertNotNull(store.get("pending"))
        Outbox(store).send(network, true)
        assertNull(store.get("pending"))
        assertEquals(
            prompt,
            store
                .get(sessionDraftKey(endpoint, "/v1/directs/created-chat/prompt"))!!
                .getString("prompt"),
        )
    }

    @Test
    fun followUpConfirmationSurvivesPersistenceWithoutConsumingTheActionOnOpen() {
        val store = MemoryRecords()
        val request =
            PendingDelivery(
                endpoint,
                "POST",
                "/v1/directs/chat/finish/intent/none",
                JSONObject().put("request_id", "follow-up").toString(),
                directAction = "action/chat/message",
            )
        Outbox(store).prepare(request)
        val persisted = requireNotNull(store.get("pending"))
        assertEquals(request, PendingDelivery.fromJson(persisted))
        assertEquals("action/chat/message", DirectAction.confirmedFollowUp(persisted))
        assertEquals(
            "",
            DirectAction.confirmedFollowUp(
                JSONObject(persisted.toString()).put("path", "/v1/tasks/submit")
            ),
        )
        val legacy = request.toJson().apply { remove("direct_action") }
        assertNull(PendingDelivery.fromJson(legacy).directAction)
        assertEquals("", DirectAction.confirmedFollowUp(legacy))
    }

    private fun pending(id: String = "once", path: String = "/v1/commands/root/queued-prompt") =
        PendingDelivery(
            endpoint,
            "POST",
            path,
            JSONObject().put("request_id", id).put("prompt", "complete").toString(),
        )

    private fun transport(action: (String, String, Any?) -> Any) =
        object : OutboxTransport {
            override val endpoint = this@OutboxRepositoryTest.endpoint

            override fun exchange(method: String, path: String, body: Any?): Any =
                action(method, path, body)
        }

    private fun receipt(id: String = "once") =
        JSONObject().put("request_id", id).put("root", "root").put("command_id", "accepted")

    @Test
    fun uncertainSendSurvivesRepositoryRecreationAndReusesOriginalIdentity() {
        val store = MemoryRecords()
        Outbox(store).prepare(pending())
        val sent = mutableListOf<String>()
        val network = transport { _, _, body ->
            sent.add((body as JSONObject).getString("request_id"))
            if (sent.size == 1) throw IOException("response lost after acceptance")
            receipt()
        }
        assertThrows(IOException::class.java) { Outbox(store).send(network, false) }
        assertNotNull(store.get("pending"))
        Outbox(store).send(network, true)
        assertEquals(listOf("once", "once"), sent)
        assertNull(store.get("pending"))
    }

    @Test
    fun wrongReceiptNeverClearsRequestAndFurtherPromptsKeepTheirOwnIdentity() {
        val store = MemoryRecords()
        val outbox = Outbox(store)
        outbox.prepare(pending())
        assertThrows(IllegalStateException::class.java) {
            outbox.send(transport { _, _, _ -> receipt("different") }, false)
        }
        assertEquals("once", store.pendingId())
        outbox.prepare(pending("new"))
        assertEquals(
            listOf("once", "new"),
            Outbox.entries(store.get("pending")).map {
                it.getJSONObject("body").getString("request_id")
            },
        )
    }

    @Test
    fun intentDeletionClearsTheOutboxOnlyForTheMatchingCancelledIntent() {
        for (suffix in listOf("/intent", "/inactive", "")) {
            val store = MemoryRecords()
            val outbox = Outbox(store)
            val path = "/v1/tasks/archived$suffix"
            outbox.prepare(pending(path = path).copy(method = "DELETE"))
            for ((id, status) in listOf("other" to "cancelled", "archived" to "done")) {
                assertThrows(IllegalStateException::class.java) {
                    outbox.send(
                        transport { _, _, _ -> JSONObject().put("id", id).put("status", status) },
                        false,
                    )
                }
                assertEquals("once", store.pendingId())
            }
            val confirmed = JSONObject().put("id", "archived").put("status", "cancelled")
            assertEquals(
                confirmed,
                outbox.send(
                    transport { method, target, _ ->
                        assertEquals("DELETE", method)
                        assertEquals(path, target)
                        confirmed
                    },
                    true,
                ),
            )
            assertNull(store.get("pending"))
        }
    }

    @Test
    fun queuedPromptsSurviveRestartAndAdvanceInOrderWithoutWaitingForAgentCompletion() {
        val store = MemoryRecords()
        Outbox(store).prepare(pending("first"))
        Outbox(store).prepare(pending("second"))
        Outbox(store).prepare(pending("third"))
        for (id in listOf("first", "second", "third")) {
            Outbox(store)
                .send(
                    transport { _, _, body ->
                        assertEquals(id, (body as JSONObject).getString("request_id"))
                        receipt(id)
                    },
                    false,
                )
        }
        assertNull(store.get("pending"))
    }

    @Test
    fun promptSubmittedDuringAnInFlightSendSurvivesItsLostResponseAndRetry() {
        val store = MemoryRecords()
        Outbox(store).prepare(pending("first"))
        assertThrows(IOException::class.java) {
            Outbox(store)
                .send(
                    transport { _, _, _ ->
                        Outbox(store).prepare(pending("interjection"))
                        throw IOException("response lost")
                    },
                    false,
                )
        }
        assertEquals(
            listOf("first", "interjection"),
            Outbox.entries(store.get("pending")).map {
                it.getJSONObject("body").getString("request_id")
            },
        )
        Outbox(store).send(transport { _, _, _ -> receipt("first") }, true)
        assertEquals(
            "interjection",
            store.get("pending")!!.getJSONObject("body").getString("request_id"),
        )
        Outbox(store).send(transport { _, _, _ -> receipt("interjection") }, false)
        assertNull(store.get("pending"))
    }

    @Test
    fun guardedDraftDeletionWaitsForEarlierDeliveryAndKeepsItsRevision() {
        val store = MemoryRecords()
        val path = "/v1/tasks/draft/inactive"
        val deletion =
            PendingDelivery(
                endpoint,
                "DELETE",
                path,
                JSONObject()
                    .put("request_id", "delete-draft")
                    .put("expected_revision", 8)
                    .put("execution_command", JSONObject.NULL)
                    .toString(),
            )
        Outbox(store).prepare(pending("earlier"))
        Outbox(store).prepare(deletion)
        assertThrows(IllegalStateException::class.java) { Outbox(store).prepare(deletion) }
        Outbox(store).send(transport { _, _, _ -> receipt("earlier") }, false)
        Outbox(store)
            .send(
                transport { method, target, body ->
                    assertEquals("DELETE", method)
                    assertEquals(path, target)
                    val request = body as JSONObject
                    assertEquals("delete-draft", request.getString("request_id"))
                    assertEquals(8, request.getInt("expected_revision"))
                    JSONObject().put("id", "draft").put("status", "cancelled")
                },
                false,
            )
        assertNull(store.get("pending"))
    }

    @Test
    fun anotherFactoryAndNonPromptMutationsCannotJoinTheQueue() {
        val store = MemoryRecords()
        Outbox(store).prepare(pending())
        assertThrows(IllegalStateException::class.java) {
            Outbox(store).prepare(pending("other").copy(endpoint = "https://other.example"))
        }
        assertThrows(IllegalStateException::class.java) {
            Outbox(store).prepare(pending("action", "/v1/tasks/task/action"))
        }
        assertEquals(1, Outbox.entries(store.get("pending")).size)
    }

    @Test
    fun rejectedChatPromptRestoresAnEmptyDraftAndStillAdvancesToTheNextPrompt() {
        for (newer in listOf(false, true)) {
            val store = MemoryRecords()
            val path = "/v1/directs/chat/prompt"
            val key = sessionDraftKey(endpoint, path)
            Outbox(store).prepare(pending("rejected", path).copy(draftPath = path))
            Outbox(store).prepare(pending("next", path).copy(draftPath = path))
            if (newer) store.put(key, JSONObject().put("prompt", "new draft"))
            assertThrows(Api.HttpFailure::class.java) {
                Outbox(store).send(transport { _, _, _ -> throw Api.HttpFailure(409) }, false)
            }
            assertEquals(
                "next",
                store.get("pending")!!.getJSONObject("body").getString("request_id"),
            )
            assertEquals(
                if (newer) "new draft" else "complete",
                store.get(key)!!.getString("prompt"),
            )
        }
    }

    @Test
    fun lateCompletionCannotEraseAnotherPendingDelivery() {
        val store = MemoryRecords()
        val outbox = Outbox(store)
        outbox.prepare(pending())
        outbox.send(
            transport { _, _, _ ->
                store.put("pending", pending("new").toJson())
                receipt()
            },
            false,
        )
        assertEquals("new", store.pendingId())
    }

    @Test
    fun rejectedDraftRestoresOnlyWhenNoNewerDraftExists() {
        for (newer in listOf(false, true)) {
            val store = MemoryRecords()
            val body =
                JSONObject()
                    .put("request_id", "draft")
                    .put("project_id", "project")
                    .put("prompt", "submitted")
            val request = PendingDelivery(endpoint, "POST", "/v1/tasks", body.toString())
            val draftKey = "draft:$endpoint:project"
            Outbox(store).prepare(request)
            if (newer) store.put(draftKey, JSONObject().put("prompt", "newer edits"))
            assertThrows(Api.HttpFailure::class.java) {
                Outbox(store).send(transport { _, _, _ -> throw Api.HttpFailure(409) }, false)
            }
            assertNull(store.get("pending"))
            assertEquals(
                if (newer) "newer edits" else "submitted",
                store.get(draftKey)?.getString("prompt"),
            )
        }
    }

    @Test
    fun authTimeoutRateLimitServerErrorAndCancellationAllRetainPendingRequest() {
        val failures =
            listOf(
                Api.HttpFailure(401),
                Api.HttpFailure(408),
                Api.HttpFailure(429),
                Api.HttpFailure(503),
                InterruptedException("cancelled"),
            )
        for (failure in failures) {
            val store = MemoryRecords()
            Outbox(store).prepare(pending())
            assertThrows(Exception::class.java) {
                Outbox(store).send(transport { _, _, _ -> throw failure }, false)
            }
            assertEquals("once", store.pendingId())
        }
    }

    @Test
    fun durableWriteFailureNeverStartsTransportAndFailedClearKeepsRetryIdentity() {
        val store = MemoryRecords()
        store.failWrite = true
        assertThrows(IOException::class.java) { Outbox(store).prepare(pending()) }
        assertNull(store.get("pending"))
        store.failWrite = false
        Outbox(store).prepare(pending())
        store.failWrite = true
        assertThrows(IOException::class.java) {
            Outbox(store).send(transport { _, _, _ -> receipt() }, false)
        }
        assertEquals("once", store.pendingId())
    }

    @Test
    fun reconciliationUsesExistingReleaseReceiptInsteadOfPostingAgain() {
        val store = MemoryRecords()
        Outbox(store).prepare(pending("release", "/v1/projects/project/releases"))
        val methods = mutableListOf<String>()
        Outbox(store)
            .send(
                transport { method, path, _ ->
                    methods.add(method)
                    assertEquals("/v1/projects/project/releases/release", path)
                    JSONObject().put("release", JSONObject().put("id", "release"))
                },
                true,
            )
        assertEquals(listOf("GET"), methods)
        assertNull(store.get("pending"))
    }

    @Test
    fun otherFactoryIsRejectedBeforeTransportAndLegacyMissingMethodMeansPost() {
        val store = MemoryRecords()
        val old = pending().toJson().apply { remove("method") }
        store.put("pending", old)
        assertEquals("POST", PendingDelivery.fromJson(old).method)
        val wrong =
            object : OutboxTransport {
                override val endpoint = "https://different.example"

                override fun exchange(method: String, path: String, body: Any?): Any =
                    error("Wrong Factory must not receive the request")
            }
        assertThrows(Exception::class.java) { Outbox(store).send(wrong, true) }
        assertNotNull(store.get("pending"))
    }

    @Test
    fun pendingSnapshotCannotBeMutatedThroughOriginalJsonOrReturnedBody() {
        val body = JSONObject().put("request_id", "once").put("prompt", "original")
        val snapshot = PendingDelivery(endpoint, "POST", "/v1/tasks", body.toString())
        body.put("prompt", "changed")
        snapshot.body().put("prompt", "also changed")
        assertEquals("original", snapshot.body().getString("prompt"))
        assertEquals(snapshot, PendingDelivery.fromJson(snapshot.toJson()))
    }
}
