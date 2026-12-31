package dev.yoloforge.mobile

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ConversationActionsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun queuedConversationActionUsesTheCurrentBlockerAndCurrentCallback() {
        lateinit var host: ConversationActionView
        val calls = ArrayList<String>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ConversationActionView(context).also {
                        host = it
                        it.show("Umsetzung einreihen", null, { calls.add("old") })
                    }
                }
            )
        }
        val click =
            requireNotNull(
                compose
                    .onNodeWithContentDescription("Umsetzung einreihen")
                    .fetchSemanticsNode()
                    .config[SemanticsActions.OnClick]
                    .action
            )
        compose.runOnIdle {
            host.show(
                "Umsetzung einreihen",
                "Keine Verbindung zur Factory.",
                { calls.add("blocked") },
            )
            click()
            assertTrue(calls.isEmpty())
        }
        compose.onNodeWithContentDescription("Umsetzung einreihen").assertIsNotEnabled()
        compose.runOnIdle {
            host.show("Umsetzung einreihen", null, { calls.add("new") })
            click()
            assertEquals(listOf("new"), calls)
        }
    }

    @Test
    fun historyDisclosureIsLocalAndFullOutputOnlyLoadsAfterAnExplicitAction() {
        val expanded = HashSet<String>()
        val content =
            AutomationPreview.from("Factory · Git · Erfolgreich", "**wortgetreu**\noutput", true)
        var loads = 0
        compose.setContent {
            YoloTheme {
                AutomationBlockScreen(
                    "git/1",
                    "Factory · Git · Erfolgreich",
                    content,
                    FactoryStyle.GREEN,
                    expanded,
                    "Vollständiges Log",
                    full = { loads++ },
                )
            }
        }
        compose.runOnIdle {
            assertTrue(expanded.isEmpty())
            assertEquals(0, loads)
        }
        compose.onNodeWithText(content.preview).assertDoesNotExist()
        compose.onNodeWithContentDescription("Factory · Git · Erfolgreich").performClick()
        compose.onNodeWithText(content.preview).assertExists()
        compose.runOnIdle {
            assertEquals(setOf("git/1"), expanded)
            assertEquals(0, loads)
        }
        compose.onNodeWithText("Vollständiges Log").performClick()
        compose.runOnIdle { assertEquals(1, loads) }
        compose.onNodeWithContentDescription("Factory · Git · Erfolgreich").performClick()
        compose.onNodeWithText(content.preview).assertDoesNotExist()
        compose.runOnIdle { assertTrue(expanded.isEmpty()) }
    }

    @Test
    fun integratorValidationIsACompactTimelineRowThatOpensOutputOnlyOnClick() {
        var loads = 0
        val title = "Integrationsvalidierung #42 · Erfolgreich"
        compose.setContent {
            YoloTheme {
                FactoryTimelineActionScreen(title, false, true, FactoryStyle.GREEN) { loads++ }
            }
        }
        compose.onNodeWithText("Integrationsvalidierung #42", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Erfolgreich", useUnmergedTree = true).assertExists()
        compose
            .onNodeWithContentDescription("Deterministischer Schritt", useUnmergedTree = true)
            .assertExists()
        compose.runOnIdle { assertEquals(0, loads) }
        compose.onNodeWithContentDescription(title).performClick()
        compose.runOnIdle { assertEquals(1, loads) }
    }
}
