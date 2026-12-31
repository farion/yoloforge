package dev.yoloforge.mobile

import android.content.Intent
import android.graphics.Rect
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppFlowTest : AppFlowFixture() {
    @Test
    fun projectOverlayAndManagementAgainstRustServer() {
        val arguments = InstrumentationRegistry.getArguments()
        val endpoint = arguments.getString("factoryEndpoint")
        val key = arguments.getString("factoryKey")
        Assume.assumeNotNull(endpoint, key)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        vault.put("credentials", null)
        vault.put("pending", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            fill("Factory-Adresse (HTTPS)", requireNotNull(endpoint))
            fill("Zugangsschlüssel", requireNotNull(key))
            click("Anmelden")
            click("Navigation öffnen")
            val shortcut = waitView("+ Intent", false)
            compose.openProjectChooser()
            compose.waitForProjectOption("Android acceptance")
            instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            compose.waitForProjectPopupClosed()

            selectProject("Projekt auswählen", "Android acceptance")
            val pause = waitView("Factory-Menü", false)
            click("Factory-Menü")
            click("Projekt pausieren")
            waitForProjectPause(requireNotNull(endpoint), key, true)
            val deadline = System.nanoTime() + 5000000000L
            while (pause.isAttachedToWindow() && System.nanoTime() < deadline) Thread.sleep(50)
            assertFalse(pause.isAttachedToWindow())
            click("Navigation öffnen")
            click("Factory-Menü")
            click("Projekt fortsetzen")
            waitForProjectPause(requireNotNull(endpoint), key, false)
        } finally {
            instrument.runOnMainSync({ activity.finish() })
        }
    }

    @Test
    fun draftAndReleaseScreensAgainstRustServer() {
        val args = InstrumentationRegistry.getArguments()
        val endpoint = args.getString("factoryEndpoint")
        val key = args.getString("factoryKey")
        Assume.assumeNotNull(endpoint, key)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        vault.put("credentials", null)
        vault.put("pending", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            fill("Factory-Adresse (HTTPS)", requireNotNull(endpoint))
            fill("Zugangsschlüssel", requireNotNull(key))
            click("Anmelden")
            click("Navigation öffnen")
            selectProject("Projekt auswählen", "Android acceptance")
            click("Navigation öffnen")
            click("Releases")
            waitLabel("Noch keine Releases.")
            click("Navigation öffnen")
            click("+ Intent")
            fill("Was soll bearbeitet werden?", "Android draft parity")
            val composer = compose.intentInputId()
            selectIntentMode("Entwurf")
            click("Entwurf")
            compose.waitForIntentDetach(composer)
            click("Entwurf")
            click("Android draft parity")
            assertEquals("Android draft parity", compose.intentText())
            instrument.runOnMainSync({
                assertFalse(hasLabel(activity.getWindow().getDecorView(), "Verlauf"))
            })
            fill("Was soll bearbeitet werden?", "Unsent Android edit")
            click("Zurück")
            click("Android draft parity")
            assertEquals("Unsent Android edit", compose.intentText())
            openAndDismissCompactIntentDeleteDialog()
            assertEquals("Unsent Android edit", compose.intentText())
        } finally {
            instrument.runOnMainSync({ activity.finish() })
        }
    }

    @Test
    fun draftLockAndConfirmedReleaseAgainstRustServer() {
        val args = InstrumentationRegistry.getArguments()
        val endpoint = args.getString("factoryEndpoint")
        val key = args.getString("factoryKey")
        val id = args.getString("draftFixtureId")
        val expires = requireNotNull(args.getString("draftExpiresMs"))
        Assume.assumeNotNull(endpoint, key, id, expires)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        vault.put("credentials", null)
        vault.put("pending", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            fill("Factory-Adresse (HTTPS)", requireNotNull(endpoint))
            fill("Zugangsschlüssel", requireNotNull(key))
            click("Anmelden")
            click("Navigation öffnen")
            selectProject("Projekt auswählen", "Android acceptance")
            val api = Api(requireNotNull(endpoint), key)
            val project =
                api.view(JSONObject().put("view", "metadata"))
                    .snapshot
                    .getJSONArray("projects")
                    .getJSONObject(0)
                    .getString("id")
            val releasePath = "/v1/projects/" + project + "/releases"
            val taskPath = "/v1/tasks/" + id
            val initial = api.request("GET", taskPath, null).getLong("revision")
            click("Navigation öffnen")
            click("Intents")
            click("Entwurf")
            click("Draft lock fixture")
            val deadline = System.nanoTime() + 10000000000L
            while (vault.get("pending") != null && System.nanoTime() < deadline) Thread.sleep(50)
            assertNull("Definitive lock rejection must clear outbox", vault.get("pending"))
            assertTrue(System.currentTimeMillis() < expires.toLong())
            assertEquals(initial, api.request("GET", taskPath, null).getLong("revision"))
            assertFalse(compose.intentInputExists())

            waitLabel("Intents")
            click("Navigation öffnen")
            click("Releases")
            click("Neues Release")
            fill("Anzahl", "0")
            fill("Testnotiz", "Android confirmation fixture")
            click("Release starten")
            val back = dialogNode("Zurück")
            assertEquals(
                0,
                api.request("GET", releasePath, null).getJSONArray("history").length().toLong(),
            )
            assertTrue(back.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            assertEquals(
                0,
                api.request("GET", releasePath, null).getJSONArray("history").length().toLong(),
            )
            click("Release starten")
            assertTrue(dialogNode("Starten").performAction(AccessibilityNodeInfo.ACTION_CLICK))
            dialogNode("Release-Log")
            for (i in 0..5) {
                val history = api.request("GET", releasePath, null).getJSONArray("history")
                if (
                    history.length() == 1 &&
                        "succeeded" == history.getJSONObject(0).optString("status")
                )
                    break
                Thread.sleep(200)
            }
            assertTrue(
                dialogNode("Release aktualisieren")
                    .performAction(AccessibilityNodeInfo.ACTION_CLICK)
            )
            dialogNode("SIMULATED: no script executed\n")
            assertTrue(
                dialogNode("Release-Log schließen")
                    .performAction(AccessibilityNodeInfo.ACTION_CLICK)
            )
            waitLabel("Release-Verlauf")
            click("Kein Tag gesetzt")
            dialogNode("SIMULATED: no script executed\n")
            assertTrue(
                dialogNode("Release-Log schließen")
                    .performAction(AccessibilityNodeInfo.ACTION_CLICK)
            )

            Thread.sleep(kotlin.math.max(0, expires.toLong() - System.currentTimeMillis() + 200))
            click("Navigation öffnen")
            click("Intents")
            click("Entwurf")
            click("Draft lock fixture")
            assertEquals("Draft lock fixture", compose.intentText())
            fill("Was soll bearbeitet werden?", "Android after lock expiry")
            selectIntentMode("Entwurf")
            click("Entwurf")
            waitView("Android after lock expiry", false)
        } finally {
            instrument.runOnMainSync({ activity.finish() })
        }
    }

    @Test
    fun validKeySignsInAndInvalidKeyIsNotSaved() {
        val arguments = InstrumentationRegistry.getArguments()
        val endpoint = arguments.getString("factoryEndpoint")
        val key = arguments.getString("factoryKey")
        Assume.assumeNotNull(endpoint, key)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        vault.put("credentials", null)
        vault.put("pending", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            fill("Factory-Adresse (HTTPS)", requireNotNull(endpoint))
            fill("Zugangsschlüssel", "invalid-test-key")
            compose.clickText("Anmelden")
            compose.waitForText("Zugang abgelehnt. Prüfe den Zugangsschlüssel.")
            compose.waitForActionEnabled("Anmelden", true)
            assertNull("An invalid key must not be stored", vault.get("credentials"))
            fill("Zugangsschlüssel", requireNotNull(key))
            click("Anmelden")
            waitView("Navigation öffnen", false)
            click("Navigation öffnen")
            compose.openProjectChooser()
            compose.waitForProjectOption("Android acceptance")
            assertTrue(
                "The verified key must be stored in the vault",
                key == requireNotNull(vault.get("credentials")).getString("token"),
            )
        } finally {
            instrument.runOnMainSync({ activity.finish() })
        }
    }

    @Test
    fun accessKeyQuestionAndPromptAgainstRustServer() {
        val arguments = InstrumentationRegistry.getArguments()
        val endpoint = arguments.getString("factoryEndpoint")
        val key = arguments.getString("factoryKey")
        Assume.assumeNotNull(endpoint, key)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        vault.put("credentials", null)
        vault.put("pending", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            fill("Factory-Adresse (HTTPS)", requireNotNull(endpoint))
            fill("Zugangsschlüssel", requireNotNull(key))
            click("Anmelden")
            click("Navigation öffnen")
            assertLabel("Overview")
            selectProject("Projekt auswählen", "Android acceptance")
            assertLabel("Overview")
            assertLabel("Projektlogo: Android acceptance")
            click("+ Intent")
            compose.waitForIntentInput()
            click("Zurück")
            click("Navigation öffnen")
            click("Chats")
            waitView("Android UI acceptance", false)
            click("Navigation öffnen")
            click("Agenten")
            assertLabel("Agenten")
            click("Navigation öffnen")
            click("Infrastructure")
            waitLabel("Android fixture")
            click("Navigation öffnen")
            click("Log")
            compose.waitForTextContaining("[Factory]  question.created")
            click("Navigation öffnen")
            click("Chats")
            click("Android UI acceptance")
            waitLabel("OpenCode")
            fill("name", "Android UI proof")
            click("Antwort senden")
            waitLabel("Antwort gespeichert – wartet auf OpenCode")
            click("Zurück")
            waitLabel("Chats")
            click("Navigation öffnen")
            click("+ Intent")
            fill("Was soll bearbeitet werden?", "Prompt from Android UI")
            click("Erweiterte Optionen")
            clickMenuItem("Runner: Auto Runner")
            clickMenuItem("Android fixture")
            click("Zurück")
            click("Navigation öffnen")
            click("+ Intent")
            assertEquals("Prompt from Android UI", compose.intentText())
            val monitor = instrument.addMonitor(MainActivity::class.java.getName(), null, false)
            instrument.runOnMainSync({ activity.recreate() })
            val replacement = instrument.waitForMonitorWithTimeout(monitor, 10000)
            instrument.removeMonitor(monitor)
            assertNotNull("Activity must be recreated", replacement)
            activity = replacement
            assertEquals("Prompt from Android UI", compose.intentText())
            selectIntentMode("Einreihen")
            click("Einreihen")
            waitLabel("Intents")
            val credential = requireNotNull(vault.get("credentials"))
            val api = Api(credential.getString("base"), credential.getString("token"))
            val view = api.view(JSONObject().put("view", "overview"))
            val snapshot = view.snapshot
            var answered = false
            var created = false
            for (i in 0..<snapshot.getJSONArray("questions").length()) {
                val q = snapshot.getJSONArray("questions").getJSONObject(i)
                if (
                    q.optJSONObject("answer") != null &&
                        "Android UI proof" == q.getJSONObject("answer").optString("name")
                )
                    answered = true
            }
            for (t in view.flow().list("tickets")) {
                if ("Prompt from Android UI" == t.optString("preview")) {
                    created = true
                    assertFalse(
                        "Runner choice must survive saved draft",
                        t.isNull("requested_runner"),
                    )
                }
            }
            assertTrue("Question answer must reach real Factory API", answered)
            assertTrue("Prompt must reach real Factory API", created)
            assertNull(vault.get("pending"))
            click("Navigation öffnen")
            click("Chats")
            click("Android UI acceptance")
            click("OpenCode-Aktionen")
            val archive = dialogNode("Archiv und Anhänge")
            val bounds = Rect()
            archive.getBoundsInScreen(bounds)
            val now = SystemClock.uptimeMillis()
            for (action in intArrayOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                val event =
                    MotionEvent.obtain(
                        now,
                        now,
                        action,
                        bounds.centerX().toFloat(),
                        bounds.centerY().toFloat(),
                        0,
                    )
                try {
                    assertTrue(instrument.getUiAutomation().injectInputEvent(event, true))
                } finally {
                    event.recycle()
                }
            }
            waitView("Anhang speichern: proof.bin", false)
            click("Naechste Seite")
            waitView("Zum Anfang", false)
            click("Zum Anfang")
            waitView("Anhang speichern: proof.bin", false)
        } finally {
            context.stopService(Intent(context, EventService::class.java))
            instrument.runOnMainSync({ activity.finish() })
        }
    }
}
