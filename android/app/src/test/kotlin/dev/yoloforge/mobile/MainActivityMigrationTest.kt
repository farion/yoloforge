package dev.yoloforge.mobile

import androidx.activity.ComponentActivity
import java.lang.reflect.Modifier
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class MainActivityMigrationTest {
    @Test fun activityEntryPointIsTheRealComponentActivityRatherThanALegacyFacade() {
        assertEquals(ComponentActivity::class.java, MainActivity::class.java.superclass)
    }

    @Test fun javaCallersKeepAllFiveStaticEntryPoints() {
        val signatures = mapOf(
            "questionOpen" to arrayOf(JSONObject::class.java),
            "previewableImage" to arrayOf(JSONObject::class.java),
            "intentPrompt" to arrayOf(JSONObject::class.java),
            "intentTitle" to arrayOf(JSONObject::class.java),
            "editDraftKey" to arrayOf(String::class.java, String::class.java),
        )
        signatures.forEach { (name, arguments) ->
            assertTrue(name, Modifier.isStatic(MainActivity::class.java.getMethod(name, *arguments).modifiers))
        }
    }

    @Test fun apiClientSynchronizationStillLocksTheActivityInstance() {
        val method = MainActivity::class.java.declaredMethods.single {
            it.name.substringBefore('$') == "api" && it.parameterCount == 0 && it.returnType == Api::class.java
        }
        assertTrue(Modifier.isSynchronized(method.modifiers))
        assertFalse(Modifier.isStatic(method.modifiers))
    }

    @Test fun staticDraftKeysAndUnmodifiedUserFacingTitlesRemainInteroperable() {
        assertEquals("intent-edit:https://factory:ticket", MainActivity.editDraftKey("https://factory", "ticket"))
        assertEquals("Intent wird bearbeitet...", MainActivity.intentTitle(JSONObject()))
        assertEquals(" \nAuftrag ä\t ", MainActivity.intentTitle(JSONObject().put("intent_title", " \nAuftrag ä\t ")))
        assertEquals("Erste Zeile\n\n  Zweite Zeile", MainActivity.intentPrompt(
            JSONObject().put("prompt", "Erste Zeile\n\n  Zweite Zeile")))
    }
}
