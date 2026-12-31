package dev.yoloforge.mobile

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextReplacement
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class LoginComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun lastEditIsSubmittedOnlyByAnExplicitClickAndRetryNoticesDoNotSubmitAgain() {
        val form = LoginFormState("https://factory.example")
        val requests = ArrayList<String>()
        var cancellations = 0
        compose.setContent {
            YoloTheme {
                LoginScreen(
                    form,
                    {
                        form.request()?.let {
                            requests.add(it.secret)
                            form.active = true
                        }
                    },
                    {
                        cancellations++
                        form.active = false
                        form.notice = LoginNotice()
                    },
                )
            }
        }
        compose
            .onNodeWithContentDescription("Zugangsschlüssel")
            .performTextReplacement("latest-key")
        compose.onNodeWithContentDescription("Zugangsschlüssel").performImeAction()
        compose.runOnIdle { assertTrue(requests.isEmpty()) }
        compose.onNodeWithText("Anmelden").performClick()
        compose.onNodeWithText("Anmelden").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Factory-Adresse (HTTPS)").assertIsNotEnabled()
        compose.runOnIdle {
            form.notice = LoginNotice("Wiederholung geplant", LoginNoticeKind.WAITING)
            assertEquals(listOf("latest-key"), requests)
        }
        compose.onNodeWithText("Wiederholung geplant").assertExists()
        compose.onNodeWithText("Abbrechen").performClick()
        compose.onNodeWithText("Anmelden").assertIsEnabled()
        compose.runOnIdle {
            assertEquals(1, cancellations)
            assertEquals(1, requests.size)
        }
    }

    @Test
    fun secretsAreMaskedAndValidationErrorsDoNotCauseImplicitActions() {
        val form = LoginFormState()
        var submits = 0
        compose.setContent {
            YoloTheme {
                LoginScreen(
                    form,
                    {
                        submits++
                        form.request()
                    },
                    {},
                )
            }
        }
        compose.onNodeWithText("Anmelden").performClick()
        compose.onNodeWithText("Factory-Adresse eingeben").assertExists()
        compose
            .onNodeWithContentDescription("Factory-Adresse (HTTPS)")
            .performTextReplacement("https://factory.example")
        compose
            .onNodeWithContentDescription("Zugangsschlüssel")
            .performTextReplacement("private-key")
        compose
            .onNodeWithContentDescription("Zugangsschlüssel")
            .assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
        compose.runOnIdle { assertEquals(1, submits) }
    }

    @Test
    fun remoteLoginShowsCredentialsDirectlyWithoutFactoryModeSelection() {
        val form = LoginFormState("https://factory.example")
        var submits = 0
        compose.setContent { YoloTheme { LoginScreen(form, { submits++ }, {}) } }
        compose.onNodeWithContentDescription("Factory-Adresse (HTTPS)").assertIsEnabled()
        compose.onNodeWithContentDescription("Zugangsschlüssel").assertIsEnabled()
        compose.onNodeWithText("Lokale Factory starten").assertDoesNotExist()
        compose.onNodeWithText("Wie möchtest du deine Factory nutzen?").assertDoesNotExist()
        compose.runOnIdle { assertEquals(0, submits) }
        compose.onNodeWithText("Anmelden").performClick()
        compose.runOnIdle { assertEquals(1, submits) }
    }
}
