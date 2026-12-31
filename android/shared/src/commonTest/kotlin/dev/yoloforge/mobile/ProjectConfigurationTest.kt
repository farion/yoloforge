package dev.yoloforge.mobile

import androidx.compose.foundation.text.input.TextFieldState
import dev.yoloforge.mobile.ProjectConfigurationEntry.Add
import dev.yoloforge.mobile.ProjectConfigurationEntry.Edit
import dev.yoloforge.mobile.ProjectConfigurationEntry.LoadDetails
import dev.yoloforge.mobile.ProjectConfigurationField.Branch
import dev.yoloforge.mobile.ProjectConfigurationField.Key
import dev.yoloforge.mobile.ProjectConfigurationField.Name
import dev.yoloforge.mobile.ProjectConfigurationField.Repository
import kotlin.coroutines.Continuation
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotSame
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.cancel
import kotlinx.coroutines.job

class ProjectConfigurationTest {
    private val values =
        ProjectEditorValues(ProjectIdentityValues("Name", "OLD"), "repo", "main", false)
    private val initial = ProjectConfigurationSnapshot(values, 7)
    private val scope = CoroutineScope(Dispatchers.Unconfined)
    private val model = ProjectConfiguration(scope)

    private fun TextFieldState.replace(value: String) = edit { replace(0, length, value) }

    @Test
    fun onlyAProjectSummaryNeedsTheDetailLoad() {
        val summary = Any()
        val detail = Any()
        assertEquals(Add, ProjectConfigurationEntry.from(null) { error("No project to classify") })
        assertEquals(LoadDetails, ProjectConfigurationEntry.from(summary) { it === summary })
        assertEquals(Edit, ProjectConfigurationEntry.from(detail) { it === summary })
    }

    @Test
    fun editorSubmitsNormalizedValuesAndExplicitLogAccess() {
        val state = ProjectEditorState(initial)
        assertFalse(state.crossProjectLogs)
        state.identity.name.replace("  Neuer Name\t")
        state.identity.key.replace("proj9")
        state.repository.replace(" repository ")
        state.branch.replace(" release ")
        state.crossProjectLogs = true
        val expected =
            ProjectEditorValues(
                ProjectIdentityValues("Neuer Name", "PROJ9"),
                "repository",
                "release",
                true,
            )
        assertEquals(ProjectConfigurationUpdate("request", expected, 7), state.submit("request"))
        state.identity.key.replace("")
        state.crossProjectLogs = false
        val revoked =
            expected.copy(identity = expected.identity.copy(key = ""), crossProjectLogs = false)
        assertEquals(ProjectConfigurationUpdate("disable", revoked, 7), state.submit("disable"))
    }

    @Test
    fun validationKeepsInputAndAppliesOriginalTrimAndKeyRules() {
        val state = ProjectEditorState(initial)
        state.identity.name.replace(" \t")
        assertNull(state.submit("id"))
        assertEquals("Projektname fehlt.", state.identity.error(Name))
        state.identity.name.replace("\u00a0")
        state.identity.key.replace("123")
        assertNull(state.submit("id"))
        assertNull(state.identity.error(Name))
        assertEquals(
            "1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben.",
            state.identity.error(Key),
        )
        state.identity.key.replace("abcdefghij")
        state.repository.replace("")
        assertNull(state.submit("id"))
        assertEquals("Repository fehlt.", state.error(Repository))
        state.repository.replace("repo")
        state.branch.replace("")
        assertNull(state.submit("id"))
        assertNull(state.error(Repository))
        assertEquals("Basisbranch fehlt.", state.error(Branch))
        state.identity.name.replace("")
        assertNull(state.submit("id"))
        assertEquals("Projektname fehlt.", state.identity.error(Name))
        assertNull(state.error(Branch))
        state.identity.name.replace("\u00a0")
        assertEquals("abcdefghij", state.identity.key.text.toString())
        state.branch.replace("main")
        assertEquals(
            ProjectIdentityValues("\u00a0", "ABCDEFGHIJ"),
            state.submit("id")?.values?.identity,
        )
        assertNull(state.identity.error(Name))
        assertNull(state.identity.error(Key))
        assertNull(state.error(Branch))
    }

    @Test
    fun onlyAChangedServerRevisionRefreshesLogAccessAndNeverOverwritesTextDrafts() {
        val state = model.editor("factory/path", initial)
        state.identity.name.replace("Entwurf")
        state.crossProjectLogs = true
        assertSame(state, model.editor("factory/path", initial))
        assertTrue(state.crossProjectLogs)
        val refreshed =
            ProjectConfigurationSnapshot(
                values.copy(identity = ProjectIdentityValues("Serverwert", "OLD")),
                8,
            )
        assertSame(state, model.editor("factory/path", refreshed))
        assertFalse(state.crossProjectLogs)
        assertEquals("Entwurf", state.identity.name.text.toString())
        assertEquals(8L, state.submit("save")?.expectedRevision)
    }

    @Test
    fun draftIsRetainedAcrossScreenReconstructionAndOnlyItsMatchingReceiptClearsIt() {
        val state = model.editor("factory/path", initial)
        state.identity.name.replace("Erhaltener Entwurf")
        assertSame(state, model.editor("factory/path", initial))
        state.submit("request")
        model.savedEditor("factory/path", "other-request")
        assertSame(state, model.editor("factory/path", initial))
        state.identity.name.replace("Neuerer Entwurf")
        model.savedEditor("factory/path", "request")
        assertSame(state, model.editor("factory/path", initial))
        state.submit("next-request")
        model.savedEditor("factory/path", "next-request")
        assertNotSame(state, model.editor("factory/path", initial))
    }

    @Test
    fun creationKeepsManagedDefaultsAndLogoAndProtectsNewerInputFromOldReceipts() {
        val state = model.create("factory")
        assertFalse(state.canContinue())
        assertEquals("Projektname fehlt.", state.identity.error(Name))
        state.identity.name.replace("Projekt")
        model.importLogo(state) { ProjectLogoPayload("logo") }
        assertTrue(state.canContinue())
        val submission = requireNotNull(state.submit("request"))
        assertEquals("factory:managed", submission.repository)
        assertEquals("main", submission.branch)
        assertEquals(ProjectIdentityValues("Projekt", ""), submission.identity)
        assertEquals(ProjectLogoPayload("logo"), submission.logo)
        state.removeLogo()
        model.created("factory", "request")
        assertSame(state, model.create("factory"))
        state.submit("new-request")
        model.created("other", "new-request")
        assertSame(state, model.create("factory"))
        model.created("factory", "new-request")
        assertNull(model.creation)
    }

    @Test
    fun logoImportIsExplicitSerialAndCannotPublishIntoASupersedingDraft() {
        val old = model.create("one")
        old.identity.name.replace("Privater Entwurf")
        model.importLogo(old) { ProjectLogoPayload("existing") }
        old.submit("previous")
        lateinit var late: Continuation<ProjectLogoPayload>
        model.importLogo(old) { suspendCoroutine { late = it } }
        assertTrue(old.logoLoading)
        model.importLogo(old) { error("A second read must not start") }
        assertNull(old.logoError)
        assertFalse(old.canContinue())
        assertNull(old.submit("while-loading"))
        old.removeLogo()
        assertEquals(ProjectLogoPayload("existing"), old.logo)
        model.created("one", "previous")
        assertSame(old, model.creation)

        val next = model.create("two")
        assertNotSame(old, next)
        assertEquals("", next.identity.name.text.toString())
        assertTrue(late.context.job.isCancelled)
        late.resume(ProjectLogoPayload("old"))
        assertNull(next.logo)
        assertNull(next.logoError)
        assertFalse(old.logoLoading)
        model.importLogo(old) { error("A superseded draft must not start a read") }
        assertFalse(old.logoLoading)
        model.importLogo(next) { ProjectLogoPayload("new") }
        assertEquals(ProjectLogoPayload("new"), next.logo)
        assertFalse(next.logoLoading)
    }

    @Test
    fun failedLogoImportKeepsThePreviousImageAndLeavesTheFormEditable() {
        val draft = model.create("factory")
        draft.identity.name.replace("Projekt")
        model.importLogo(draft) { ProjectLogoPayload("existing") }
        model.importLogo(draft) { error("broken") }
        assertFalse(draft.logoLoading)
        assertEquals(ProjectLogoPayload("existing"), draft.logo)
        assertTrue(draft.logoError.orEmpty().contains("16 MiB"))
        assertTrue(draft.canContinue())
        model.importLogo(draft) { ProjectLogoPayload("replaced") }
        assertEquals(ProjectLogoPayload("replaced"), draft.logo)
        assertNull(draft.logoError)
    }

    @Test
    fun cancelledHostDoesNotStartImports() {
        val draft = model.create("factory")
        scope.cancel()
        model.importLogo(draft) { error("A cancelled host must not start any read") }
        assertFalse(draft.logoLoading)
        assertNull(draft.logoError)
    }

    @Test
    fun switchingFactoriesClearsLoadingEvenBeforeTheQueuedReadStarts() {
        val queued = ArrayDeque<Runnable>()
        val dispatcher =
            object : CoroutineDispatcher() {
                override fun dispatch(context: CoroutineContext, block: Runnable) {
                    queued.addLast(block)
                }
            }
        val config = ProjectConfiguration(CoroutineScope(dispatcher))
        val old = config.create("factory/old")
        var reads = 0
        config.importLogo(old) {
            reads++
            ProjectLogoPayload("old")
        }
        assertTrue(old.logoLoading)
        val next = config.create("factory/new")
        assertFalse(old.logoLoading)
        while (queued.isNotEmpty()) queued.removeFirst().run()
        assertEquals(0, reads)
        assertNull(next.logo)
        assertFalse(next.logoLoading)
    }
}
