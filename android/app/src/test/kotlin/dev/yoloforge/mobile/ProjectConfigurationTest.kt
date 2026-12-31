package dev.yoloforge.mobile

import java.io.ByteArrayInputStream
import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectConfigurationTest {
    private fun project() =
        JSONObject("""{"name":"Name","key":"OLD","repository":"repo","base_branch":"main"}""")

    private fun text(field: androidx.compose.foundation.text.input.TextFieldState, value: String) {
        field.edit { replace(0, length, value) }
    }

    @Test
    fun logAccessDefaultsOffAndRevocationIsExplicit() {
        val state = ProjectEditorState(project())
        assertFalse(state.crossProjectLogs)
        state.crossProjectLogs = true
        assertTrue(requireNotNull(state.body("enable", 1)).getBoolean("cross_project_logs"))
        val saved = ProjectEditorState(project().put("cross_project_logs", true))
        assertTrue(saved.crossProjectLogs)
        saved.crossProjectLogs = false
        assertFalse(requireNotNull(saved.body("disable", 2)).getBoolean("cross_project_logs"))
    }

    @Test
    fun editorReadsLastCanonicalInputsAndPreservesWireFieldsAndBlankKeyOmission() {
        val state = ProjectEditorState(project())
        text(state.identity.name, "  Neuer Name\t")
        text(state.identity.key, "proj9")
        text(state.repository, " repository ")
        text(state.branch, " release ")
        val body = requireNotNull(state.body("request", 42))
        assertEquals("Neuer Name", body.getString("name"))
        assertEquals("PROJ9", body.getString("key"))
        assertEquals("repository", body.getString("repository"))
        assertEquals("release", body.getString("base_branch"))
        assertEquals("request", body.getString("request_id"))
        assertEquals(42, body.getLong("expected_revision"))
        assertFalse(body.has("runner_mapping"))
        text(state.identity.key, "")
        assertFalse(requireNotNull(state.body("next", 43)).has("key"))
    }

    @Test
    fun validationPreservesInputsAndOriginalTrimAndPrefixRules() {
        val state = ProjectEditorState(project())
        text(state.identity.name, " \t")
        assertNull(state.body("id", 1))
        assertEquals("Projektname fehlt.", state.identity.errors["name"])
        text(state.identity.name, "\u00a0")
        text(state.identity.key, "123")
        assertNull(state.body("id", 1))
        assertTrue(state.identity.errors.containsKey("key"))
        text(state.identity.key, "abcdefghij")
        text(state.repository, "")
        assertNull(state.body("id", 1))
        assertEquals("Repository fehlt.", state.errors["repository"])
        text(state.repository, "repo")
        text(state.branch, "")
        assertNull(state.body("id", 1))
        assertEquals("Basisbranch fehlt.", state.errors["branch"])
        assertEquals("abcdefghij", state.identity.key.text.toString())
        text(state.branch, "main")
        assertEquals("\u00a0", requireNotNull(state.body("id", 1)).getString("name"))
    }

    @Test
    fun draftIsRetainedAcrossScreenReconstructionAndOnlyItsMatchingReceiptClearsIt() {
        val model = ProjectConfigurationViewModel()
        val state = model.editor("factory/path", project())
        text(state.identity.name, "Erhaltener Entwurf")
        assertSame(state, model.editor("factory/path", project().put("name", "Serverwert")))
        state.body("request", 1)
        model.savedEditor("factory/path", "other-request")
        assertSame(state, model.editor("factory/path", project()))
        text(state.identity.name, "Neuerer Entwurf")
        model.savedEditor("factory/path", "request")
        assertSame(state, model.editor("factory/path", project()))
        state.body("next-request", 2)
        model.savedEditor("factory/path", "next-request")
        assertNotSame(state, model.editor("factory/path", project()))
    }

    @Test
    fun creationKeepsManagedDefaultsAndLogoAndProtectsNewerInputFromOldReceipts() {
        val model = ProjectConfigurationViewModel()
        val state = model.create("factory")
        text(state.identity.name, "Projekt")
        state.logo = JSONObject().put("png_base64", "logo")
        val body = requireNotNull(state.body("request"))
        assertEquals("factory:managed", body.getString("repository"))
        assertEquals("main", body.getString("base_branch"))
        assertFalse(body.has("key"))
        assertEquals("logo", body.getJSONObject("logo").getString("png_base64"))
        assertFalse(body.has("runner_mapping"))
        text(state.identity.name, "Neuer Name")
        model.created("factory", "request")
        assertSame(state, model.create("factory"))
        state.body("new-request")
        model.created("other", "new-request")
        assertSame(state, model.create("factory"))
        model.created("factory", "new-request")
        assertNull(model.creation)
    }

    @Test
    fun historicalProjectMappingIsNotForwardedAsAnUpdateField() {
        val historical = project().put("runner_mapping", JSONObject().put("runner", "old-runner"))
        val state = ProjectEditorState(historical)
        val body = requireNotNull(state.body("request", 7))
        assertFalse(body.has("runner_mapping"))
        assertEquals("Name", body.getString("name"))
        assertEquals("repo", body.getString("repository"))
        assertEquals("main", body.getString("base_branch"))
        assertEquals("old-runner", historical.getJSONObject("runner_mapping").getString("runner"))
    }

    @Test
    fun switchingFactoriesDoesNotReuseAnotherFactoriesCreationDraft() {
        val model = ProjectConfigurationViewModel()
        val old = model.create("one")
        text(old.identity.name, "Privater Entwurf")
        val next = model.create("two")
        assertNotSame(old, next)
        assertEquals("", next.identity.name.text.toString())
        model.created("one", "request")
        assertSame(next, model.creation)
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

    @Test
    fun logoImportIsExplicitSerialAndCannotPublishIntoASupersedingDraft() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectConfigurationViewModel()
            val old = model.create("one")
            var reads = 0
            val result = CompletableDeferred<JSONObject>()
            model.importLogo(old) {
                reads++
                result.await()
            }
            assertTrue(old.logoLoading)
            model.importLogo(old) {
                reads++
                JSONObject()
            }
            runCurrent()
            assertEquals(1, reads)
            val next = model.create("two")
            result.complete(JSONObject().put("png_base64", "old"))
            runCurrent()
            assertNull(next.logo)
            assertNull(next.logoError)
            assertFalse(old.logoLoading)
            model.importLogo(next) { JSONObject().put("png_base64", "new") }
            runCurrent()
            assertEquals("new", next.logo!!.getString("png_base64"))
            assertFalse(next.logoLoading)
        } finally {
            Dispatchers.resetMain()
        }
    }

    @Test
    fun failedLogoImportKeepsThePreviousImageAndLeavesTheFormEditable() = runTest {
        Dispatchers.setMain(StandardTestDispatcher(testScheduler))
        try {
            val model = ProjectConfigurationViewModel()
            val draft = model.create("factory")
            draft.logo = JSONObject().put("png_base64", "existing")
            model.importLogo(draft) { throw IOException("broken") }
            runCurrent()
            assertFalse(draft.logoLoading)
            assertEquals("existing", draft.logo!!.getString("png_base64"))
            assertTrue(draft.logoError!!.contains("16 MiB"))
        } finally {
            Dispatchers.resetMain()
        }
    }
}
