package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "en-rUS-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class AdministrationComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun applicationSettingsExposeTheSharedLocalLanguageForm() {
        var selected: SettingsAction? = null
        compose.setContent { YoloTheme { AppSettingsScreen("test") { selected = it } } }
        compose.onNodeWithText("Language").performClick()
        assertEquals(SettingsAction.LANGUAGE, selected)
    }

    @Test
    fun destructiveConfirmationLocalizesItsMessageWithoutTranslatingTheEntryName() {
        var confirmed = false
        compose.setContent {
            YoloTheme {
                SettingsConfirmation(
                    "Eintrag löschen?",
                    settingsMessage(SettingsMessage.ValueDelete, "Werte"),
                    {},
                    { confirmed = true },
                )
            }
        }
        compose.onNodeWithText("Delete entry?").assertIsDisplayed()
        compose.onNodeWithText("Permanently delete “Werte”?").assertIsDisplayed()
        compose.onNodeWithText("Confirm").performClick()
        assertTrue(confirmed)
    }

    @Test
    fun projectEditorLocalizesFieldLabelsWithoutTranslatingUserInput() {
        compose.setContent {
            val editor = remember {
                ProjectEditorState(
                    ProjectConfigurationSnapshot(
                        ProjectEditorValues(
                            ProjectIdentityValues("Werte", "PROJ"),
                            "factory:managed",
                            "main",
                            false,
                        ),
                        1,
                    )
                )
            }
            YoloTheme { ProjectEditorScreen(editor) {} }
        }
        compose.onNodeWithText("Project name").assertIsDisplayed()
        compose.onNodeWithText("Base branch").assertIsDisplayed()
        compose.onNodeWithText("Werte").assertIsDisplayed()
        compose.onNodeWithText("Values").assertDoesNotExist()
    }

    @Test
    fun conflictRequiresAChoiceBeforeSavingAndLocalizesTheActions() {
        lateinit var editor: SettingsEntryEditor
        compose.setContent {
            val scope = rememberCoroutineScope()
            editor = remember {
                SettingsEntryEditor(scope).apply {
                    open("MCP", "one", JsonObject(mapOf("name" to JsonPrimitive("Old"))))
                    edit("name", JsonPrimitive("Mine"))
                    receiveConflict(JsonObject(mapOf("name" to JsonPrimitive("Server"))))
                }
            }
            YoloTheme { SettingsEntryLayout(editor, {}) {} }
        }
        compose.onNodeWithText("Save").assertIsNotEnabled()
        compose.onNodeWithText("Apply my changes to the latest version").performClick()
        compose.onNodeWithText("Save").assertIsEnabled()
        compose.runOnIdle {
            assertNull(editor.incoming)
            assertEquals("Mine", editor.draft.settingsText("name"))
        }
    }

    @Test
    fun secretEditorMasksInputAndKeepsSaveVisibleOutsideShortScrollingForm() {
        lateinit var editor: SettingsEntryEditor
        compose.setContent {
            val scope = rememberCoroutineScope()
            editor = remember {
                SettingsEntryEditor(scope).apply {
                    open(
                        "Provider",
                        "factory-openrouter-one",
                        JsonObject(
                            mapOf(
                                "provider" to JsonPrimitive(SettingsProvider.OpenRouter.name),
                                "name" to JsonPrimitive("Existing"),
                            )
                        ),
                    )
                }
            }
            YoloTheme {
                Box(Modifier.width(360.dp).height(240.dp)) {
                    ProviderSettingsEditor(editor, emptyList(), {}, {}, {}, {}, {}, {})
                }
            }
        }
        compose.onNodeWithText("Save").assertIsDisplayed().assertIsNotEnabled()
        compose.onNodeWithText("API key").performScrollTo()
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.Password)).assertExists()
        compose.onNodeWithText("Name").performScrollTo().performTextReplacement("Changed")
        compose.onNodeWithText("Save").assertIsDisplayed().assertIsEnabled()
        compose.onNodeWithText("Cancel").performClick()
        compose.runOnIdle {
            assertTrue(editor.confirmDiscard)
            assertEquals("Changed", editor.draft.settingsText("name"))
        }
    }

    @Test
    @Config(qualifiers = "de-rDE-mdpi")
    fun germanResourcesTranslateOnlyApplicationLabelsNotProjectNames() {
        compose.setContent {
            val scope = rememberCoroutineScope()
            YoloTheme {
                SettingsEntryLayout(remember { SettingsEntryEditor(scope) }, {}) {
                    SettingsHeading("Default-Modelle")
                    SettingsLink("Default Models", "User-owned text") {}
                }
            }
        }
        compose.onNodeWithText("Default-Modelle").assertIsDisplayed()
        compose.onNodeWithText("Default Models").assertIsDisplayed()
        compose.onNodeWithText("User-owned text").assertIsDisplayed()
        compose.onNodeWithText("Speichern").assertIsDisplayed()
    }
}
