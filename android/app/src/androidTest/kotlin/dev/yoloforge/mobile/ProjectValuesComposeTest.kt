package dev.yoloforge.mobile

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ProjectValuesComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun tableKeepsSecretsMaskedShadowMetadataAndExplicitRowActions() {
        val data =
            ProjectValuesData(
                listOf(
                    ProjectValueEntry(
                        ProjectValueKind.VALUE,
                        "PLAIN",
                        "Originaltext",
                        "line one\nline two",
                        shadowsFactory = true,
                    ),
                    ProjectValueEntry(
                        ProjectValueKind.SECRET,
                        "SECRET",
                        "Secret-Beschreibung",
                        "MUST_NOT_RENDER",
                    ),
                )
            )
        val actions = ArrayList<String>()
        compose.setContent {
            YoloTheme {
                ProjectValuesScreen(
                    ProjectValuesState.Ready(data),
                    "Werte und Secrets konnten nicht geladen werden.",
                    { projectValuePainter(it) },
                    { _, kind -> actions.add("add:${kind.wireName}") },
                    { _, entry -> actions.add("edit:${entry.key}") },
                    { actions.add("delete:$it") },
                    { fail("Unexpected reload") },
                )
            }
        }
        compose.onNodeWithText("MUST_NOT_RENDER", useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithText("Gespeichert (verdeckt)", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("line one line two", useUnmergedTree = true).assertExists()
        compose
            .onNodeWithText("PLAIN", useUnmergedTree = true)
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.StateDescription,
                    "Überschreibt Factory-Eintrag",
                )
            )
        compose.runOnIdle { assertTrue(actions.isEmpty()) }
        compose.onNodeWithTag("project-value-add-secret").performClick()
        compose
            .onNode(
                hasContentDescription("Bearbeiten") and
                    hasAnyAncestor(hasTestTag("project-value-secret-SECRET"))
            )
            .performClick()
        compose
            .onNode(
                hasContentDescription("Löschen") and
                    hasAnyAncestor(hasTestTag("project-value-value-PLAIN"))
            )
            .performClick()
        compose.runOnIdle {
            assertEquals(listOf("add:secret", "edit:SECRET", "delete:PLAIN"), actions)
        }
    }

    @Test
    fun failureOnlyRetriesWhenTheUserChoosesReload() {
        var reloads = 0
        compose.setContent {
            YoloTheme {
                ProjectValuesScreen(
                    ProjectValuesState.Failed,
                    "Werte und Secrets konnten nicht geladen werden.",
                    { projectValuePainter(it) },
                    { _, _ -> fail() },
                    { _, _ -> fail() },
                    { fail() },
                    { reloads++ },
                )
            }
        }
        compose.runOnIdle { assertEquals(0, reloads) }
        compose.onNodeWithText("Neu laden").performClick()
        compose.runOnIdle { assertEquals(1, reloads) }
    }
}
