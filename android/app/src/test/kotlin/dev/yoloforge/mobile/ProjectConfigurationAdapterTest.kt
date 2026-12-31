package dev.yoloforge.mobile

import java.io.ByteArrayInputStream
import java.io.IOException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProjectConfigurationAdapterTest {
    @Test
    fun editorRoundTripPreservesWireFieldsAndOmitsHistoryAndBlankKey() {
        val historical =
            JSONObject(
                """{"name":"Name","key":"OLD","repository":"repo","base_branch":"main",
                    "revision":7,"runner_mapping":{"runner":"old-runner"}}"""
            )
        val state = ProjectEditorState(historical.configurationSnapshot())
        assertFalse(state.crossProjectLogs)
        state.crossProjectLogs = true
        val body = requireNotNull(state.submit("request")).toJson()
        assertEquals("Name", body.getString("name"))
        assertEquals("OLD", body.getString("key"))
        assertEquals("repo", body.getString("repository"))
        assertEquals("main", body.getString("base_branch"))
        assertEquals("request", body.getString("request_id"))
        assertEquals(7L, body.getLong("expected_revision"))
        assertTrue(body.getBoolean("cross_project_logs"))
        assertFalse(body.has("runner_mapping"))
        assertEquals("old-runner", historical.getJSONObject("runner_mapping").getString("runner"))
        val saved =
            ProjectEditorState(historical.put("cross_project_logs", true).configurationSnapshot())
        assertTrue(saved.crossProjectLogs)
        saved.crossProjectLogs = false
        saved.identity.key.edit { replace(0, length, "") }
        val revoked = requireNotNull(saved.submit("disable")).toJson()
        assertFalse(revoked.getBoolean("cross_project_logs"))
        assertFalse(revoked.has("key"))
    }

    @Test
    fun creationUsesTheExistingManagedPayloadAndEncodesTheTypedLogo() {
        val body =
            ProjectConfigurationCreation(
                    "request",
                    ProjectIdentityValues("Projekt", ""),
                    ProjectLogoPayload("logo"),
                )
                .toJson()
        assertEquals("request", body.getString("request_id"))
        assertEquals("Projekt", body.getString("name"))
        assertEquals("factory:managed", body.getString("repository"))
        assertEquals("main", body.getString("base_branch"))
        assertEquals("logo", body.getJSONObject("logo").getString("png_base64"))
        assertFalse(body.has("key"))
        assertFalse(body.has("runner_mapping"))
        assertFalse(body.has("cross_project_logs"))
        assertFalse(body.has("expected_revision"))
    }

    @Test
    fun imageInputLimitsAcceptTheExactBoundaryAndRejectTheNextByte() {
        assertArrayEquals(
            byteArrayOf(1, 2, 3),
            ProjectLogoRepository.bounded(ByteArrayInputStream(byteArrayOf(1, 2, 3)), 3),
        )
        assertArrayEquals(
            byteArrayOf(),
            ProjectLogoRepository.bounded(ByteArrayInputStream(byteArrayOf()), 0),
        )
        assertThrows(IOException::class.java) {
            ProjectLogoRepository.bounded(ByteArrayInputStream(byteArrayOf(1, 2, 3, 4)), 3)
        }
    }
}
