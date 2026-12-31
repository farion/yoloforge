package dev.yoloforge.mobile

import android.app.Dialog
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.View.OnLayoutChangeListener
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AppActionFeedbackTest : AppFlowFixture() {
    @Test
    fun projectDeleteStaysCompactAndExplainsItsDisabledConfirmation() {
        Assume.assumeTrue(Build.VERSION.SDK_INT >= 29)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        val credentials = vault.get("credentials")
        vault.put("credentials", null)
        val main =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            ) as MainActivity
        val dialog = arrayOf<Dialog?>(null)
        try {
            activity = main
            compose.openLogin()
            val project = JSONObject().put("name", "Testprojekt")
            instrument.runOnMainSync({ dialog[0] = main.confirmProjectDeletion(project) })
            val laidOut = CountDownLatch(1)
            instrument.runOnMainSync({
                val decor = requireNotNull(requireNotNull(dialog[0]).getWindow()).getDecorView()
                if (decor.isLaidOut()) laidOut.countDown()
                else
                    decor.addOnLayoutChangeListener(
                        OnLayoutChangeListener {
                            v: View?,
                            l: Int,
                            t: Int,
                            r: Int,
                            b: Int,
                            ol: Int,
                            ot: Int,
                            or: Int,
                            ob: Int ->
                            laidOut.countDown()
                        }
                    )
            })
            assertTrue("Dialog did not lay out", laidOut.await(3, TimeUnit.SECONDS))
            val reason = "Gib zur Bestätigung den vollständigen Projektnamen ein."
            compose.waitForAction("Projekt löschen")
            compose.assertActionEnabled("Projekt löschen", false)
            compose.assertActionReason("Projekt löschen", reason)
            val deleteBounds = compose.textBounds("Löschen")
            compose.waitForControl("Zurück")
            compose.assertControlAbsent("Schließen")
            instrument.runOnMainSync({
                val decor = requireNotNull(requireNotNull(dialog[0]).getWindow()).getDecorView()
                val viewport = main.getWindow().getDecorView()
                assertTrue(
                    "Dialog width " + decor.getWidth() + " of " + viewport.getWidth(),
                    decor.getWidth() > deleteBounds[2] - deleteBounds[0] &&
                        decor.getWidth() < viewport.getWidth(),
                )
                assertTrue(
                    "Dialog height " + decor.getHeight() + " of " + viewport.getHeight(),
                    decor.getHeight() > 0 && decor.getHeight() < viewport.getHeight() * 0.65f,
                )
            })
            compose.showActionTooltip("Projekt löschen")
            compose.waitForText(reason)
            instrument.runOnMainSync({ assertTrue(requireNotNull(dialog[0]).isShowing()) })
        } finally {
            instrument.runOnMainSync({
                if (dialog[0] != null) requireNotNull(dialog[0]).dismiss()
                main.finish()
            })
            vault.put("credentials", credentials)
        }
    }

    @Test
    fun disabledActionShowsItsReasonOnHoverAndTouchWithoutClicking() {
        Assume.assumeTrue(Build.VERSION.SDK_INT >= 29)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        val credentials = vault.get("credentials")
        vault.put("credentials", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            val button = compose.nativeActionFixture(requireNotNull(activity as MainActivity?))
            val reason = "Die Anmeldung läuft bereits."
            val clicks = AtomicInteger()
            val location = IntArray(2)
            instrument.runOnMainSync({
                button.setOnClickListener(
                    View.OnClickListener { v: View? -> clicks.incrementAndGet() }
                )
                FactoryStyle.actionAvailability(button, reason, "Anmelden")
                button.getLocationOnScreen(location)
                location[0] += button.getWidth() / 2
                location[1] += button.getHeight() / 2
            })
            var now = SystemClock.uptimeMillis()
            sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, location)
            sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, location)
            assertEquals(0, clicks.get().toLong())
            assertTrue(waitForTooltip(reason, false))

            now = SystemClock.uptimeMillis()
            sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, location)
            try {
                assertTrue("Long press tooltip was not displayed", waitForTooltip(reason, true))
            } finally {
                sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, location)
            }
            assertEquals(0, clicks.get().toLong())
            assertTrue("Touch tooltip did not close", waitForTooltip(reason, false))
            now = SystemClock.uptimeMillis()
            val away = intArrayOf(location[0], location[1] - button.getHeight())
            sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, away)
            sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, location)
            assertTrue("Mouse tooltip was not displayed", waitForTooltip(reason, true))
            sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, away)
            assertTrue("Mouse tooltip did not close", waitForTooltip(reason, false))
            instrument.runOnMainSync({
                FactoryStyle.actionAvailability(button, null, "Anmelden")
                assertTrue(button.isEnabled())
                assertEquals("Anmelden", button.getTooltipText())
            })
        } finally {
            instrument.runOnMainSync({ activity.finish() })
            vault.put("credentials", credentials)
        }
    }

    @Test
    fun loadingOverlayExplainsWhyItBlocksTheUnderlyingAction() {
        Assume.assumeTrue(Build.VERSION.SDK_INT >= 29)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        val credentials = vault.get("credentials")
        vault.put("credentials", null)
        activity =
            instrument.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            val underlying = compose.nativeActionFixture(requireNotNull(activity as MainActivity?))
            val reason = "Der Factory-Stand wird gerade geladen."
            val clicks = AtomicInteger()
            val location = IntArray(2)
            instrument.runOnMainSync({
                underlying.getLocationOnScreen(location)
                location[0] += underlying.getWidth() / 2
                location[1] += underlying.getHeight() / 2
                underlying.setOnClickListener(
                    View.OnClickListener { v: View? -> clicks.incrementAndGet() }
                )
                (activity as MainActivity).loading(reason)
            })
            instrument.waitForIdleSync()
            var now = SystemClock.uptimeMillis()
            sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, location)
            sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, location)
            assertEquals(0, clicks.get().toLong())
            now = SystemClock.uptimeMillis()
            sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, location)
            try {
                assertTrue("Overlay touch tooltip was not displayed", waitForTooltip(reason, true))
            } finally {
                sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, location)
            }
            assertEquals(0, clicks.get().toLong())
            assertTrue(waitForTooltip(reason, false))
            now = SystemClock.uptimeMillis()
            val away = intArrayOf(location[0], location[1] - underlying.getHeight())
            sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, away)
            sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, location)
            assertTrue("Overlay mouse tooltip was not displayed", waitForTooltip(reason, true))
        } finally {
            instrument.runOnMainSync({ activity.finish() })
            vault.put("credentials", credentials)
        }
    }

    @Test
    fun delayedSignInExplainsItsOverlayAndRejectsRepeatInput() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                val bounds = compose.textBounds("Anmelden")
                val point = intArrayOf((bounds[0] + bounds[2]) / 2, (bounds[1] + bounds[3]) / 2)
                instrument.runOnMainSync({
                    val offset = IntArray(2)
                    activity.getWindow().getDecorView().getLocationOnScreen(offset)
                    point[0] += offset[0]
                    point[1] += offset[1]
                })
                factory.hold(SNAPSHOT, 401, "{}").use { gate ->
                    tap(point)
                    gate.await()
                    compose.assertActionEnabled("Anmelden", false)
                    compose.assertActionReason("Anmelden", "Die Anmeldung läuft bereits.")
                    compose.showActionTooltip("Anmelden")
                    compose.waitForText("Die Anmeldung läuft bereits.")
                    gate.assertSingleRequest()
                }
                compose.waitForActionEnabled("Anmelden", true)
                assertNull(vault.get("credentials"))
                assertEquals(1, factory.count(SNAPSHOT).toLong())
                factory.hold(SNAPSHOT, 200, snapshot(false)).use { gate ->
                    compose.clickText("Anmelden")
                    gate.await()
                    compose.assertActionEnabled("Anmelden", false)
                    gate.assertSingleRequest()
                }
                waitView("Navigation öffnen", false)
                assertEquals(
                    factory.endpoint(),
                    requireNotNull(vault.get("credentials")).getString("base"),
                )
                assertEquals(2, factory.count(SNAPSHOT).toLong())
            }
        )
    }

    @Test
    fun delayedProjectActionsExplainTheirOverlaysWithoutSendingTwice() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                selectDemo()
                for (pause in booleanArrayOf(true, false)) {
                    val button = if (pause) "Projekt pausieren" else "Projekt fortsetzen"
                    val action = windowControl("Factory-Menü", false)
                    click("Factory-Menü")
                    factory.reply(SNAPSHOT, 200, snapshot(pause))
                    factory.hold("POST " + PROJECT + "/pause", 200, "{}").use { gate ->
                        click(button)
                        gate.await()
                        compose.awaitActivityInput(activity)
                        compose.assertLoadingOverlayReason(
                            requireNotNull(activity as MainActivity?),
                            if (pause) "Das Projekt wird gerade pausiert."
                            else "Das Projekt wird gerade fortgesetzt.",
                        )
                        val point =
                            compose.loadingOverlayPoint(requireNotNull(activity as MainActivity?))
                        probeRequest(
                            gate,
                            button,
                            if (pause) "Das Projekt wird gerade pausiert."
                            else "Das Projekt wird gerade fortgesetzt.",
                            point,
                        )
                        assertEquals(
                            pause,
                            JSONObject(requireNotNull(gate.body)).getBoolean("paused"),
                        )
                    }
                    waitLabel("Overview")
                    val deadline = SystemClock.uptimeMillis() + 5000
                    val detached = booleanArrayOf(false)
                    do {
                        instrument.runOnMainSync({ detached[0] = !action.isAttachedToWindow() })
                        if (!detached[0]) Thread.sleep(25)
                    } while (!detached[0] && SystemClock.uptimeMillis() < deadline)
                    assertTrue("Project refresh did not replace drawer", detached[0])
                    click("Navigation öffnen")
                }
                assertEquals(2, factory.count("POST " + PROJECT + "/pause").toLong())

                val main = activity as MainActivity
                val project = demo(false)
                for (create in booleanArrayOf(true, false)) {
                    instrument.runOnMainSync({ main.projectEditor(if (create) null else project) })
                    if (create) {
                        click("Neues Projekt")
                        fill("Name des Projekts", "Testprojekt")
                        click("Weiter")
                    }
                    val saveLabel = if (create) "Projekt anlegen" else "Speichern"
                    val save = center(windowControl(saveLabel, false))
                    val route = if (create) "POST /v1/projects" else "PATCH " + PROJECT
                    factory.hold(route, 200, "{\"id\":\"demo\"}").use { gate ->
                        click(saveLabel)
                        probeRequest(
                            gate,
                            route,
                            if (create) "Das Projekt wird gerade angelegt."
                            else "Die Projekteinstellungen werden gerade gespeichert.",
                            save,
                        )
                    }
                    waitLabel("Overview")
                    assertEquals(1, factory.count(route).toLong())
                }

                instrument.runOnMainSync({ main.confirmProjectDeletion(project) })
                compose.assertActionEnabled("Projekt löschen", false)
                compose.assertActionReason(
                    "Projekt löschen",
                    "Gib zur Bestätigung den vollständigen Projektnamen ein.",
                )
                compose.clickAction("Projekt löschen")
                compose.showActionTooltip("Projekt löschen")
                compose.waitForText("Gib zur Bestätigung den vollständigen Projektnamen ein.")
                assertEquals(0, factory.count("DELETE " + PROJECT).toLong())
                compose.replaceNamedInput("Vollständiger Projektname", "Testprojekt")
                factory.reply(SNAPSHOT, 200, "{\"projects\":[]}")
                factory.hold("DELETE " + PROJECT, 200, "{}").use { gate ->
                    compose.clickAction("Projekt löschen")
                    gate.await()
                    compose.awaitActivityInput(activity)
                    probeRequest(
                        gate,
                        "Projekt löschen",
                        "Das Projekt wird gerade gelöscht.",
                        compose.loadingOverlayPoint(main),
                    )
                    assertEquals(
                        "Testprojekt",
                        JSONObject(requireNotNull(gate.body)).getString("confirm_name"),
                    )
                    assertFalse(
                        "Deleting a project must not reopen its menu",
                        controlExists("Factory-Menü"),
                    )
                }
                waitLabel("Overview")
                assertEquals(1, factory.count("DELETE " + PROJECT).toLong())
            }
        )
    }

    @Test
    fun offlineProjectActionsExplainTheirLockAfterFailedRefresh() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                selectDemo()
                click("Overview")
                for (paused in booleanArrayOf(false, true)) {
                    compose.awaitActivityInput(activity)
                    val button = if (paused) "Projekt fortsetzen" else "Projekt pausieren"
                    val refresh = windowControl("Aktualisieren", false)
                    factory.reply(SNAPSHOT, 503, "{}")
                    factory.reply("GET /v1/health", 503, "{}")
                    val before = factory.count(SNAPSHOT)
                    factory.hold(SNAPSHOT, 503, "{}").use { gate ->
                        tap(center(refresh))
                        gate.await()
                        compose.assertLoadingOverlayReason(
                            requireNotNull(activity as MainActivity?),
                            "Der Factory-Stand wird gerade geladen.",
                        )
                        compose.assertActionEnabled("Aktualisieren", false)
                        compose.assertActionReason(
                            "Aktualisieren",
                            "Der Factory-Stand wird gerade geladen.",
                        )
                        probeRequest(
                            gate,
                            "Factory-Stand aktualisieren",
                            "Der Factory-Stand wird gerade geladen.",
                            compose.loadingOverlayPoint(requireNotNull(activity as MainActivity?)),
                        )
                    }
                    waitForReplacement("Aktualisieren", refresh)
                    assertEquals(
                        "Failed refresh sends one foreground view request",
                        (before + 1).toLong(),
                        factory.count(SNAPSHOT).toLong(),
                    )
                    click("Navigation öffnen")
                    click("Factory-Menü")
                    compose.assertActionEnabled(button, false)
                    compose.assertActionReason(button, "Keine Verbindung zur Factory.")
                    compose.assertActionEnabled("Verbrauch", false)
                    compose.showActionTooltip(button)
                    compose.waitForPopupText("Keine Verbindung zur Factory.")
                    assertEquals(0, factory.count("POST " + PROJECT + "/pause").toLong())
                    instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                    click("Overview")
                    compose.awaitActivityInput(activity)
                    val offlineRefresh = windowControl("Aktualisieren", false)
                    factory.reply(SNAPSHOT, 200, snapshot(true))
                    factory.reply("GET /v1/health", 200, "{}")
                    tap(center(offlineRefresh))
                    waitForReplacement("Aktualisieren", offlineRefresh)
                    click("Navigation öffnen")
                    click("Factory-Menü")
                    compose.assertActionEnabled("Projekt fortsetzen", true)
                    compose.assertActionReason(
                        "Projekt fortsetzen",
                        "Pausiert die Intent-Verarbeitung und blockiert neue Releases. Laufende Prozesse werden nicht gestoppt.",
                    )
                    instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
                    click("Overview")
                }
            }
        )
    }

    @Test
    fun delayedArchiveAndHistoryPagesKeepTheirTooltipAndBlockDuplicates() {
        withDelayedFactory(
            FactoryFlow { factory: DelayedFactory, vault: Vault ->
                openDemoSessions(factory, vault)
                factory.reply(ARCHIVE + "1&through_revision=7", 200, archiveReply(1, false))
                factory.hold("GET /v1/commands/run/excerpt", 200, "{\"messages\":[]}").use { gate ->
                    click("Testsession")
                    gate.await()
                    assertFalse(controlExists("Ältere Einträge laden..."))
                    assertFalse(controlExists("Starte mit prompten ..."))
                    assertTrue(
                        controlExists(
                            InstrumentationRegistry.getInstrumentation()
                                .getTargetContext()
                                .getString(R.string.content_loading)
                        )
                    )
                }
                assertEquals(0, factory.count(ARCHIVE + "0").toLong())
                waitLabel("Starte mit prompten ...")
                assertFalse(controlExists("Weitere Nachrichten laden"))
                click("OpenCode-Aktionen")
                val archiveItem = dialogNode("Archiv und Anhänge")
                factory.hold(ARCHIVE + "0", 200, archiveReply(1, true)).use { gate ->
                    var clickable: AccessibilityNodeInfo? = archiveItem
                    while (clickable != null && !clickable.isClickable()) clickable =
                        clickable.getParent()
                    assertNotNull("Archive menu item is not clickable", clickable)
                    assertTrue(
                        requireNotNull(clickable).performAction(AccessibilityNodeInfo.ACTION_CLICK)
                    )
                    gate.await()
                    assertLabel("Archiv")
                    probeRequest(
                        gate,
                        "Archiv öffnen",
                        "Das Archiv wird gerade geladen.",
                        center(windowControl("Zurück", false)),
                    )
                    assertFalse(
                        "Archive back action must not open OpenCode",
                        controlExists("OpenCode-Aktionen"),
                    )
                }
                factory.hold(ARCHIVE + "1&through_revision=7", 200, archiveReply(1, false)).use {
                    gate ->
                    click("Naechste Seite")
                    probeRequest(
                        gate,
                        "Nächste Archivseite",
                        "Die Archivseite wird gerade geladen.",
                        center(windowControl("Zurück", false)),
                    )
                    assertFalse(
                        "Archive back action must not open OpenCode",
                        controlExists("OpenCode-Aktionen"),
                    )
                }
                waitLabel("Ende des Archivs")
                assertEquals(1, factory.count(ARCHIVE + "0").toLong())
                click("Zurück")
                waitLabel("OpenCode")
                click("Zurück")
                waitLabel("Chats")
                click("Navigation öffnen")
                click("Intents")
                val history = "GET /v1/tasks/intent/history"
                factory.hold(history, 200, "{\"entries\":[],\"next_before\":3}").use { gate ->
                    click("Testintent")
                    probeRequest(
                        gate,
                        "Intent-Verlauf",
                        "Der Intent-Verlauf wird gerade geladen.",
                        compose.textCenterOnScreen("Verlauf laden", activity),
                    )
                }
                factory.hold(history + "?before=3", 200, "{\"entries\":[]}").use { gate ->
                    val more = compose.textCenterOnScreen("Ältere Einträge laden", activity)
                    tap(more)
                    probeRequest(
                        gate,
                        "Älterer Intent-Verlauf",
                        "Der Intent-Verlauf wird gerade geladen.",
                        more,
                    )
                }
                assertEquals(1, factory.count(history + "?before=3").toLong())
            }
        )
    }
}
