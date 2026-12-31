package dev.yoloforge.mobile

import dev.yoloforge.mobile.ProjectValueField.DESCRIPTION
import dev.yoloforge.mobile.ProjectValueField.KEY
import dev.yoloforge.mobile.ProjectValueField.VALUE
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ProjectValueEditorTest {
    private fun entry(kind: ProjectValueKind, grants: ProjectValueGrants = ProjectValueGrants()) =
        ProjectValueEntry(kind, "TOKEN", "original", "fixture", grants)

    @Test
    fun existingSecretIsNeverPrefilledOrSentUnlessReplacementWasChosen() {
        val kind = ProjectValueKind.SECRET
        val editor = ProjectValueEditor(ProjectValueGrants(), entry(kind), kind)
        assertEquals("", editor.value)
        assertFalse(editor.sendValue)
        assertNull(editor.submission().value)
        assertTrue(editor.validate().isEmpty())
        editor.replaceSecret(true)
        assertEquals("Secret fehlt.", editor.validate()[VALUE])
        editor.value = " \r\nexact\tfixture "
        assertTrue(editor.value == editor.submission().value)
        editor.replaceSecret(false)
        assertNull(editor.submission().value)
        editor.replaceSecret(true)
        assertEquals("Secret fehlt.", editor.validate()[VALUE])
    }

    @Test
    fun grantAliasesRetainTheExactActiveIdsUntilExplicitlyToggled() {
        val kind = ProjectValueKind.VALUE
        val editor =
            ProjectValueEditor(
                ProjectValueGrants(
                    agents = listOf("merger", "integrator", "orchestrator", "orchestrator-question")
                ),
                entry(
                    kind,
                    ProjectValueGrants(agents = listOf("integrator", "orchestrator-question")),
                ),
                kind,
            )
        assertEquals(listOf("Integrator", "Orchestrator"), editor.agents.map { it.label })
        assertEquals(
            listOf("integrator", "orchestrator-question"),
            editor.submission().grants.agents,
        )
        val cleared = editor.agents[0].toggle(false)
        assertFalse(cleared.selected)
        assertEquals(listOf("merger", "integrator"), cleared.toggle(true).activeIds)
    }

    @Test
    fun valueGrantsUseCurrentAgentNamesWithoutRenamingTheIds() {
        val names =
            listOf(
                "implementer" to "Implementer",
                "reviewer" to "Reviewer",
                "merger" to "Integrator",
                "integrator" to "Integrator",
                "direct" to "Chat",
                "release-agent" to "Projekt-Engineer",
                "supervisor" to "Supervisor",
                "orchestrator" to "Orchestrator",
                "orchestrator-question" to "Orchestrator",
                "orchestrator-memory" to "Memorizer",
                "memorizer" to "Memorizer",
                "future-role" to "future-role",
            )
        val editor =
            ProjectValueEditor(
                ProjectValueGrants(agents = names.map { it.first }),
                null,
                ProjectValueKind.VALUE,
            )
        assertEquals(names, editor.agents.flatMap { grant -> grant.ids.map { it to grant.label } })
    }

    @Test
    fun valueEditsPreserveOriginalKeyForTheRouteAndDoNotTrimPayload() {
        val kind = ProjectValueKind.VALUE
        val editor = ProjectValueEditor(ProjectValueGrants(), entry(kind), kind)
        editor.key = "NEW_KEY"
        editor.description = "  Description  "
        editor.value = " a\r\nb\t "
        assertTrue(editor.validate().isEmpty())
        assertEquals("TOKEN", editor.oldKey)
        val submission = editor.submission()
        assertEquals("NEW_KEY", submission.key)
        assertEquals("  Description  ", submission.description)
        assertEquals(" a\r\nb\t ", submission.value)
    }

    @Test
    fun newSecretRequiresAValidKeyDescriptionAndNonemptyValue() {
        val editor = ProjectValueEditor(ProjectValueGrants(), null, ProjectValueKind.SECRET)
        assertEquals(setOf(KEY, DESCRIPTION, VALUE), editor.validate().keys)
        editor.key = "A".repeat(64)
        editor.description = "\u00a0"
        editor.value = " "
        assertTrue(editor.validate().isEmpty())
        for (invalid in listOf("A".repeat(65), "lowercase", "_KEY", "É", " KEY", "KEY\n")) {
            editor.key = invalid
            assertTrue(KEY in editor.validate(), invalid)
        }
    }

    @Test
    fun workflowsKeepTheirOwnIdsAndAbsentCatalogsDoNotInventGrants() {
        val kind = ProjectValueKind.VALUE
        val entry = entry(kind, ProjectValueGrants(workflows = listOf("merger")))
        val editor =
            ProjectValueEditor(
                ProjectValueGrants(workflows = listOf("release", "merger")),
                entry,
                kind,
            )
        assertEquals(listOf("release", "merger"), editor.workflows.map { it.label })
        assertEquals(listOf("merger"), editor.submission().grants.workflows)
        val withoutCatalog = ProjectValueEditor(ProjectValueGrants(), entry, kind)
        assertEquals(ProjectValueGrants(), withoutCatalog.submission().grants)
    }

    @Test
    fun emptyOrdinaryValueIsSentWhileInactiveAndUnknownGrantsStayOut() {
        val kind = ProjectValueKind.VALUE
        val catalog =
            ProjectValueGrants(listOf("reviewer", "merger", "integrator"), listOf("release"))
        val active = ProjectValueGrants(listOf("integrator", "retired"), listOf("retired"))
        val editor = ProjectValueEditor(catalog, entry(kind, active), kind)
        editor.value = ""
        editor.description = " \t\r\n"
        assertEquals(mapOf(DESCRIPTION to "Beschreibung fehlt."), editor.validate())
        editor.description = "Updated"
        assertTrue(editor.validate().isEmpty())
        val submission = editor.submission()
        assertEquals("", submission.value)
        assertEquals(ProjectValueGrants(agents = listOf("integrator")), submission.grants)
    }
}
