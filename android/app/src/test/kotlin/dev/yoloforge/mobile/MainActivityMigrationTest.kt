package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class MainActivityMigrationTest {
    @Test
    fun automationHidesPendingQuestionsUntilManualInputIsNeeded() {
        val question =
            JSONObject().put("state", "pending").put("orchestration_note", "automation pending")
        assertFalse(OpenCodeQuestion.isOpen(question))
        question.remove("orchestration_note")
        assertTrue(OpenCodeQuestion.isOpen(question))
        assertFalse(OpenCodeQuestion.isOpen(question.put("state", "answered")))
    }

    @Test
    fun previewRequiresAnImageMimeTypeEvenWhenTheNameLooksLikeAnImage() {
        val file = JSONObject().put("name", "note.png")
        assertFalse(MainActivity.previewableImage(file))
        assertFalse(MainActivity.previewableImage(file.put("mime", "text/plain")))
        assertTrue(MainActivity.previewableImage(file.put("mime", "image/png")))
    }

    @Test
    fun draftKeysAndTitlesPreserveIdentityAndWhitespace() {
        assertEquals(
            "intent-edit:https://factory:ticket",
            IntentDraftState.editKey("https://factory", "ticket"),
        )
        assertEquals("Intent wird bearbeitet...", IntentText.title(JSONObject()))
        assertEquals(
            " \nAuftrag ä\t ",
            IntentText.title(JSONObject().put("intent_title", " \nAuftrag ä\t ")),
        )
        assertEquals(
            "Erste Zeile\n\n  Zweite Zeile",
            IntentText.prompt(JSONObject().put("prompt", "Erste Zeile\n\n  Zweite Zeile")),
        )
    }
}
