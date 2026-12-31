package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ApiEngineerTest {
    @Test
    fun failedEngineerPromptPreservesTheRequestAndAttachmentsForRetry() {
        val path = "/v1/directs/engineer/prompt"
        val body =
            JSONObject(
                """{
            "request_id":"same-request", "prompt":"continue after exit code: 1", "selection":null,
            "images":[], "files":[{"name":"note.txt","mime":"text/plain","data":"dGVzdA=="}]
        }"""
            )
        val original = body.toString()
        ArchiveHttpFixture().use { http ->
            repeat(2) {
                http.reply(path, 503, """{"message":"Factory temporarily unavailable"}""")
                val failure =
                    assertThrows(Api.HttpFailure::class.java) {
                        http.client.requestJson(
                            "POST",
                            path,
                            Outbox.requestBody("POST", path, Outbox.wireBody(path, body)),
                        )
                    }
                assertEquals(503, failure.status)
                assertEquals("Factory temporarily unavailable", failure.message)
                assertFalse(Outbox.rejected(failure.status))
                assertEquals(original, body.toString())
            }
            val requests = http.requests(path)
            assertEquals(2, requests.size)
            assertEquals(requests.first(), requests.last())
            assertEquals("POST", requests.first().method)
            val sent = JSONObject(requests.first().body)
            assertEquals("same-request", sent.getString("request_id"))
            assertEquals("note.txt", sent.getJSONArray("files").getJSONObject(0).getString("name"))
        }
    }

    @Test
    fun openingUsesABodylessPostAndReturnsTheCanonicalDirect() {
        ArchiveHttpFixture().use { http ->
            val path = "/v1/projects/project/project-engineer"
            http.reply(path, json = """{"id":"canonical","release_agent":true}""")
            val pending = JSONObject().put("request_id", "local-key")
            val direct =
                http.client.requestJson("POST", path, Outbox.requestBody("POST", path, pending))
            assertEquals("canonical", (direct as JSONObject).getString("id"))
            assertEquals(
                ArchiveHttpFixture.Request("POST", "", "HTTP/1.1"),
                http.requests(path).single(),
            )
            assertEquals("local-key", pending.getString("request_id"))
        }
    }

    @Test
    fun openingReportsTheFactoryRejectionInsteadOfOnlyHttp400() {
        val cases =
            mapOf(
                """{"message":"Projekt kann nicht geöffnet werden."}""" to
                    "Projekt kann nicht geöffnet werden.",
                """{"message":""}""" to "Factory HTTP 400",
                "not JSON" to "Factory HTTP 400",
            )
        ArchiveHttpFixture().use { http ->
            for (route in listOf("project-engineer", "release-agent")) {
                val path = "/v1/projects/project/$route"
                for ((body, expected) in cases) {
                    http.reply(path, 400, body)
                    val failure =
                        assertThrows(Api.HttpFailure::class.java) {
                            http.client.request("POST", path, null)
                        }
                    assertEquals(400, failure.status)
                    assertEquals(expected, failure.message)
                }
                assertEquals(cases.size, http.count(path))
            }
        }
    }
}
