package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

class SettingsRequestsTest {
    private fun objectOf(text: String) = Json.parseToJsonElement(text) as JsonObject

    @Test
    fun projectPatchContainsOnlyEditedFieldsAndOriginalRevision() {
        val baseline =
            objectOf(
                """{"revision":7,"name":"Project","key":"PR","repository":"repo","base_branch":"main","cross_project_logs":false}"""
            )
        val draft = JsonObject(baseline + ("name" to JsonPrimitive("New name")))
        assertEquals(
            objectOf("""{"request_id":"request","expected_revision":7,"name":"New name"}"""),
            SettingsRequests.project("request", baseline, draft),
        )
    }

    @Test
    fun sessionsAndSupervisorNumbersAreJsonNumbersAndRespectServerBounds() {
        assertEquals(
            objectOf("""{"request_id":"r","expected_revision":3,"max_sessions":16}"""),
            SettingsRequests.sessions("r", objectOf("""{"revision":3,"max_sessions":"16"}""")),
        )
        for (invalid in listOf("0", "17", "-1", "1.5", "", " 2", "1e1")) {
            assertFailsWith<IllegalArgumentException> {
                SettingsRequests.sessions(
                    "r",
                    objectOf("""{"revision":3,"max_sessions":"$invalid"}"""),
                )
            }
        }
        val supervisor =
            objectOf(
                """{"revision":4,"stream_id":"stream","enabled":true,"evaluation_budget":"100","interval_seconds":"30"}"""
            )
        assertEquals(
            objectOf(
                """{"request_id":"r","expected_revision":4,"stream_id":"stream","enabled":true,"evaluation_budget":100,"interval_seconds":30}"""
            ),
            SettingsRequests.supervisor("r", supervisor),
        )
        assertFailsWith<IllegalArgumentException> {
            SettingsRequests.supervisor(
                "r",
                JsonObject(supervisor + ("evaluation_budget" to JsonPrimitive("101"))),
            )
        }
        assertFailsWith<IllegalArgumentException> {
            SettingsRequests.supervisor(
                "r",
                JsonObject(supervisor + ("interval_seconds" to JsonPrimitive("29"))),
            )
        }
    }

    @Test
    fun tokenBudgetsPreserveUnsignedPrecisionAndUnlimited() {
        val limits =
            objectOf(
                """{"revision":2,"limits":{"work":"18446744073709551615","orchestration":null,"memory":"0"}}"""
            )
        val body = SettingsRequests.budget("r", limits)
        assertEquals(
            objectOf(
                """{"request_id":"r","expected_revision":2,"limits":{"work":18446744073709551615,"orchestration":null,"memory":0}}"""
            ),
            body,
        )
        assertFalse((body.objectAt("limits").getValue("work") as JsonPrimitive).isString)
        val invalid =
            JsonObject(limits + ("limits" to objectOf("""{"work":"18446744073709551616"}""")))
        assertFailsWith<IllegalArgumentException> { SettingsRequests.budget("r", invalid) }
    }

    @Test
    fun editingProviderDoesNotSendEmptyReplacementSecret() {
        val draft = objectOf("""{"provider":"Gemini","name":"Google","key":""}""")
        assertEquals(objectOf("""{"name":"Google"}"""), providerPayload(draft, creating = false))
        assertFailsWith<IllegalArgumentException> { providerPayload(draft, creating = true) }
        val replacement = JsonObject(draft + ("key" to JsonPrimitive("new-secret")))
        assertEquals(
            objectOf("""{"name":"Google","key":"new-secret"}"""),
            providerPayload(replacement, creating = false),
        )
    }

    @Test
    fun remoteMcpKeepsStoredSecretUnlessExplicitlyReplacingOrRemovingIt() {
        val draft =
            objectOf(
                """{"revision":4,"name":"Tools","url":"https://tools.example/mcp","auth_type":"header","header_name":"Authorization","bearer":true,"key":""}"""
            )
        assertEquals(
            objectOf(
                """{"expected_revision":4,"name":"Tools","url":"https://tools.example/mcp","auth":{"type":"header","name":"Authorization","bearer":true}}"""
            ),
            remoteMcpPayload(draft),
        )
        assertEquals(
            JsonPrimitive(true),
            remoteMcpPayload(JsonObject(draft + ("remove_key" to JsonPrimitive(true))))[
                "remove_key"],
        )
        assertEquals(
            JsonNull,
            SettingsRequests.budget("r", objectOf("""{"revision":1,"limits":{}}"""))
                .objectAt("limits")["work"],
        )
    }
}
