package dev.yoloforge.mobile

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.SystemClock
import android.view.Gravity
import android.view.InputDevice
import android.view.MenuItem
import android.view.MotionEvent
import android.view.MotionEvent.PointerCoords
import android.view.MotionEvent.PointerProperties
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inspector.WindowInspector
import android.widget.Button
import android.widget.EditText
import android.widget.ListView
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import androidx.viewpager.widget.ViewPager
import dev.yoloforge.mobile.DelayedFactory.Gate
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume
import org.junit.Rule

abstract class AppFlowFixture {
    @get:Rule
    val compose: ComposeContentAssertions = ComposeContentAssertions()

    protected lateinit var activity: Activity

    protected val instrument: Instrumentation = InstrumentationRegistry.getInstrumentation()

    protected fun sendPointer(down: Long, action: Int, source: Int, location: IntArray) {
        val pointer = PointerProperties()
        pointer.id = 0
        pointer.toolType =
            if (source == InputDevice.SOURCE_MOUSE) MotionEvent.TOOL_TYPE_MOUSE else MotionEvent.TOOL_TYPE_FINGER
        val point = PointerCoords()
        point.x = location[0].toFloat()
        point.y = location[1].toFloat()
        point.pressure = (if (source == InputDevice.SOURCE_TOUCHSCREEN) 1 else 0).toFloat()
        val event = MotionEvent.obtain(
            down,
            SystemClock.uptimeMillis(),
            action,
            1,
            arrayOf<PointerProperties>(pointer),
            arrayOf<PointerCoords>(point),
            0,
            0,
            1f,
            1f,
            0,
            0,
            source,
            0
        )
        try {
            assertTrue(instrument.getUiAutomation().injectInputEvent(event, true))
        } finally {
            event.recycle()
        }
    }

    protected fun waitForTooltip(text: String, visible: Boolean): Boolean {
        val deadline = SystemClock.uptimeMillis() + 3000
        val found = booleanArrayOf(false)
        do {
            instrument.runOnMainSync(Runnable {
                found[0] = WindowInspector.getGlobalWindowViews().stream()
                    .anyMatch { view: View? -> hasVisibleTooltipText(requireNotNull(view), text) }
            })
            found[0] = found[0] || compose.hasText(text)
            if (found[0] == visible) return true
            Thread.sleep(40)
        } while (SystemClock.uptimeMillis() < deadline)
        return false
    }

    internal fun interface FactoryFlow {
        fun run(factory: DelayedFactory, vault: Vault)
    }

    internal fun withDelayedFactory(flow: FactoryFlow) {
        Assume.assumeTrue(Build.VERSION.SDK_INT >= 29)
        val context = instrument.getTargetContext()
        val vault = Vault(context)
        val credentials = vault.get("credentials")
        val pending = vault.get("pending")
        vault.put("credentials", null)
        vault.put("pending", null)
        try {
            DelayedFactory().use { factory ->
                factory.reply(SNAPSHOT, 200, snapshot(false))
                activity = instrument.startActivitySync(
                    Intent(
                        context,
                        MainActivity::class.java
                    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
                try {
                    fill("Factory-Adresse (HTTPS)", factory.endpoint())
                    fill("Zugangsschlüssel", "test-key")
                    flow.run(factory, vault)
                } finally {
                    instrument.runOnMainSync(Runnable { activity.finish() })
                    vault.put("project-choice:" + factory.endpoint(), null)
                }

            }
        } finally {
            vault.put("credentials", credentials)
            vault.put("pending", pending)
        }
    }

    protected fun center(view: View): IntArray {
        val point = IntArray(2)
        instrument.runOnMainSync(Runnable {
            assertTrue("Control has not been laid out", view.getWidth() > 0 && view.getHeight() > 0)
            val visible = Rect()
            view.getLocationOnScreen(point)
            assertTrue(
                "Control is outside its viewport: " + view.getContentDescription() + " at " + point.contentToString(),
                view.getLocalVisibleRect(visible)
            )
            point[0] += visible.centerX()
            point[1] += visible.centerY()

        })
        return point
    }

    protected fun windowControl(text: String, edit: Boolean, focusedWindow: Boolean = false): View {
        val deadline = SystemClock.uptimeMillis() + 5000
        do {
            val found = arrayOfNulls<View>(1)
            instrument.runOnMainSync(Runnable {
                for (window in WindowInspector.getGlobalWindowViews()) {
                    if (focusedWindow && !window.hasWindowFocus()) continue
                    val view = find(window, text, edit)
                    if (view != null && view.getWidth() > 0 && view.getHeight() > 0) found[0] = view
                }
            })
            found[0]?.let { return it }
            Thread.sleep(30)
        } while (SystemClock.uptimeMillis() < deadline)
        throw AssertionError("Missing laid-out control: " + text)
    }

    protected fun tap(point: IntArray) {
        val now = SystemClock.uptimeMillis()
        sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, point)
        sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, point)
    }

    protected fun probeBlocked(
        state: String?,
        reason: String,
        point: IntArray,
        stillBlocked: Runnable
    ) {
        val inputWindow = compose.focusedWindow()
        tap(point)
        stillBlocked.run()
        compose.awaitComposeIdle()
        assertTrue(state + ": tap tooltip did not close", waitForTooltip(reason, false))
        compose.awaitWindowInput(inputWindow)
        var now = SystemClock.uptimeMillis()
        sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, point)
        try {
            assertTrue(
                state + ": no visible long-press tooltip: " + reason,
                waitForTooltip(reason, true)
            )
        } finally {
            sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, point)
        }
        stillBlocked.run()
        assertTrue(state + ": touch tooltip did not close", waitForTooltip(reason, false))
        compose.awaitWindowInput(inputWindow)
        now = SystemClock.uptimeMillis()
        sendPointer(
            now,
            MotionEvent.ACTION_HOVER_MOVE,
            InputDevice.SOURCE_MOUSE,
            intArrayOf(point[0], point[1] + 28)
        )
        sendPointer(now, MotionEvent.ACTION_HOVER_MOVE, InputDevice.SOURCE_MOUSE, point)
        assertTrue(state + ": no visible mouse tooltip: " + reason, waitForTooltip(reason, true))
        sendPointer(now, MotionEvent.ACTION_HOVER_EXIT, InputDevice.SOURCE_MOUSE, point)
        stillBlocked.run()
        assertTrue(state + ": mouse tooltip did not close", waitForTooltip(reason, false))
        compose.awaitWindowInput(inputWindow)
    }

    protected fun probeRequest(gate: Gate, state: String?, reason: String, point: IntArray) {
        gate.await()
        probeBlocked(state, reason, point, Runnable { gate.assertSingleRequest() })
    }

    protected fun selectDemo() {
        click("Anmelden")
        click("Navigation öffnen")
        selectProject("Projekt auswählen", "Testprojekt")
        waitView("Factory-Menü", false)
    }

    protected fun assertIntentPill(title: String, label: String, color: Int) {
        compose.assertWorkCard(title, label, color)
    }

    protected fun assertFilterTabs(active: Int, vararg labels: String?) {
        compose.assertCollectionTabs(active, labels.map { requireNotNull(it) }.toTypedArray())
    }

    protected fun waitForDetach(view: View) {
        val deadline = SystemClock.uptimeMillis() + 5000
        val detached = booleanArrayOf(false)
        do {
            instrument.runOnMainSync(Runnable { detached[0] = !view.isAttachedToWindow() })
            if (!detached[0]) Thread.sleep(25)
        } while (!detached[0] && SystemClock.uptimeMillis() < deadline)
        assertTrue("Previous composer stayed attached after confirmation", detached[0])
    }

    protected fun selectIntentMode(label: String) {
        compose.clickAction("Einreichmodus wählen")
        clickMenuItem(label)
    }

    protected fun clickMenuItem(label: String) {
        var node: AccessibilityNodeInfo? = dialogNode(label)
        while (node != null) {
            if (node.isClickable() && ("android.widget.ListView" != node.getClassName()
                    .toString()) && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)
            ) return
            node = node.getParent()
        }
        instrument.runOnMainSync(Runnable {
            assertTrue(
                "Missing popup menu item: " + label,
                WindowInspector.getGlobalWindowViews().stream()
                    .anyMatch { window: View? -> clickMenuItem(window, label) })
        })
    }

    protected fun clickMenuItem(view: View?, label: String): Boolean {
        if (view is ListView && view.hasWindowFocus() && view.isShown()) {
            for (i in 0..<view.getChildCount()) {
                val position = view.getFirstVisiblePosition() + i
                val item = view.getItemAtPosition(position)
                if (item is MenuItem && label.contentEquals(item.getTitle())) return view.performItemClick(
                    view.getChildAt(i),
                    position,
                    view.getItemIdAtPosition(position)
                )
            }
        }
        if (view is ViewGroup) for (i in 0..<view.getChildCount()) if (clickMenuItem(
                view.getChildAt(
                    i
                ), label
            )
        ) return true
        return false
    }

    protected fun controlExists(text: String): Boolean {
        if (compose.hasText(text) || compose.hasAction(text)) return true
        val exists = booleanArrayOf(false)
        instrument.runOnMainSync(Runnable {
            exists[0] = WindowInspector.getGlobalWindowViews().stream()
                .anyMatch { window: View? -> find(requireNotNull(window), text, false) != null }
        })
        return exists[0]
    }

    protected fun assertSnapped(pager: ViewPager, column: Int) {
        val deadline = SystemClock.uptimeMillis() + 2000
        val actual = IntArray(3)
        var previouslySnapped = false
        do {
            instrument.runOnMainSync(Runnable {
                actual[0] = pager.getCurrentItem()
                actual[1] = pager.getScrollX()
                actual[2] = Int.Companion.MAX_VALUE
                for (i in 0..<pager.getChildCount()) {
                    val lane = pager.getChildAt(i)
                    if (lane.getWidth() > 0 && ("overview-lane-" + column) == lane.getTag()) actual[2] =
                        lane.getLeft()
                }

            })
            val snapped =
                actual[2] != Int.Companion.MAX_VALUE && actual[0] == column && kotlin.math.abs(actual[1] - actual[2]) <= 1
            if (snapped && previouslySnapped) return
            previouslySnapped = snapped
            Thread.sleep(50)
        } while (SystemClock.uptimeMillis() < deadline)
        fail("Expected column " + (column + 1) + " at x=" + actual[2] + ", got " + (actual[0] + 1) + " at x=" + actual[1])
    }

    protected fun swipe(view: View, fromX: Float, fromY: Float, toX: Float, toY: Float) {
        val points = Array<IntArray>(11) { IntArray(2) }
        instrument.runOnMainSync(Runnable {
            val p = IntArray(2)
            view.getLocationOnScreen(p)
            for (i in points.indices) {
                val step = i / 10f
                points[i][0] = p[0] + Math.round(view.getWidth() * (fromX + step * (toX - fromX)))
                points[i][1] = p[1] + Math.round(view.getHeight() * (fromY + step * (toY - fromY)))
            }

        })
        val now = SystemClock.uptimeMillis()
        sendPointer(now, MotionEvent.ACTION_DOWN, InputDevice.SOURCE_TOUCHSCREEN, points[0])
        for (i in 1..<points.size) {
            SystemClock.sleep(15)
            sendPointer(now, MotionEvent.ACTION_MOVE, InputDevice.SOURCE_TOUCHSCREEN, points[i])
        }
        // The vertical test is a drag, not a fling that would still be settling during the next swipe.
        if (kotlin.math.abs(toY - fromY) > kotlin.math.abs(toX - fromX)) SystemClock.sleep(120)
        sendPointer(now, MotionEvent.ACTION_UP, InputDevice.SOURCE_TOUCHSCREEN, points[10])
    }

    protected fun waitForReplacement(label: String, previous: View?) {
        val deadline = SystemClock.uptimeMillis() + 5000
        do {
            if (windowControl(label, false) !== previous) return
            Thread.sleep(25)
        } while (SystemClock.uptimeMillis() < deadline)
        fail("Screen was not rebuilt: " + label)
    }

    internal fun openDemoSessions(factory: DelayedFactory, vault: Vault) {
        vault.put("project-choice:" + factory.endpoint(), JSONObject().put("id", "demo"))
        click("Anmelden")
        click("Navigation öffnen")
        click("Chats")
    }

    protected fun assertNewestEntryVisible(scroll: ScrollView, newest: View) {
        val deadline = SystemClock.uptimeMillis() + 5000
        val visible = booleanArrayOf(false)
        do {
            instrument.runOnMainSync(Runnable {
                visible[0] =
                    scroll.getScrollY() > 0 && !scroll.canScrollVertically(1) && newest.getGlobalVisibleRect(
                        Rect()
                    )
            })
            if (!visible[0]) Thread.sleep(30)
        } while (!visible[0] && SystemClock.uptimeMillis() < deadline)
        assertTrue("The newest entry must be visible at the end of the transcript", visible[0])
    }

    protected fun find(view: View, text: String, edit: Boolean): View? {
        if (!view.isShown()) return null
        if (!edit && view is NavigationRowView && view.textBlocks().contains(text)) return view
        if (!edit && view is WorkCardView && view.textBlocks().contains(text)) return view
        if (!edit && view is CollectionContent && view.textBlocks().contains(text)) return view
        if (!edit && view is ProjectFactoryMenuView && text == "Factory-Menü") return view
        if (!edit && view is NavigationActionView && view.label == text) return view
        if (!edit && view is PhaseSelectorView && view.textBlocks().contains(text)) return view
        if (!edit && view is ConversationActionView && view.textBlocks().contains(text)) return view
        if (edit && view is EditText && text.contentEquals((view as EditText).getHint())) return view
        if (!edit && view.isClickable() && (text == view.getContentDescription()
                    || "Overview" == text && view.getContentDescription().toString()
                .startsWith("Overview · ") || view is TextView && (view !is EditText) && text.contentEquals(
                (view as TextView).getText()
            ) || view is Button && (view as Button).getText().toString().startsWith(text))
        ) return view
        if (view is ViewGroup) {
            val group = view as ViewGroup
            for (i in 0..<group.getChildCount()) {
                val found = find(group.getChildAt(i), text, edit)
                if (found != null) return found
            }
        }
        return null
    }

    protected fun waitView(text: String, edit: Boolean): View {
        val deadline = System.nanoTime() + 20000000000L
        while (System.nanoTime() < deadline) {
            val found = arrayOfNulls<View>(1)
            instrument.runOnMainSync(Runnable {
                found[0] = find(activity.getWindow().getDecorView(), text, edit)
            })
            found[0]?.let { return it }
            Thread.sleep(50)
        }
        throw AssertionError("Missing UI control: " + text)
    }

    protected fun choosePhase(current: String?, next: String) {
        click("Ansicht auswählen: " + current)
        click(next)
    }

    protected fun click(label: String) {
        if (compose.clickMigrated(label)) return
        if (label == "Anmelden") {
            compose.clickText(label)
            return
        }
        if (label.startsWith("Bild vergrößern: ")) {
            compose.clickAction(label)
            return
        }
        if (label == "Bildvorschau schließen" || label.startsWith("Bild entfernen: ")) {
            compose.clickAction(label)
            return
        }
        if (compose.intentInputExists()) {
            if (mutableSetOf<String>(
                    "Erweiterte Optionen",
                    "Bilder und Dateien hinzufügen",
                    "Intent löschen"
                ).contains(label)
            ) {
                compose.clickAction(label)
                return
            }
            if (mutableSetOf<String>(
                    "Einreihen",
                    "Einreihen & neu",
                    "Entwurf",
                    "Entwurf & neu",
                    "Speichern"
                ).contains(label)
            ) {
                compose.clickText(label)
                return
            }
        }
        if (mutableSetOf<String>(
                "Prompt senden",
                "Antwort abgeben",
                "Antworten absenden",
                "Prüfen & absenden"
            ).contains(label)
        ) {
            compose.clickAction(label)
            return
        }
        if (label == "Navigation öffnen" && !controlExists(label)) {
            instrument.runOnMainSync(Runnable {
                val time = SystemClock.uptimeMillis()
                val start = FactoryStyle.dp(activity, 2).toFloat()
                val end = FactoryStyle.dp(activity, 100).toFloat()
                val y = FactoryStyle.dp(activity, 160).toFloat()
                for (action in intArrayOf(
                    MotionEvent.ACTION_DOWN,
                    MotionEvent.ACTION_MOVE,
                    MotionEvent.ACTION_UP
                )) {
                    val event = MotionEvent.obtain(
                        time, time + 50, action,
                        if (action == MotionEvent.ACTION_DOWN) start else end, y, 0
                    )
                    activity.dispatchTouchEvent(event)
                    event.recycle()
                }

            })
            return
        }
        val view = windowControl(label, false, true)
        instrument.runOnMainSync(Runnable { view.performClick() })
    }

    protected fun hasLabel(view: View, label: String): Boolean {
        return findLabel(view, label) != null
    }

    protected fun findLabel(view: View, label: String): View? {
        if (!view.isShown()) return null
        if (label == view.getContentDescription() || view is TextView && label.contentEquals((view as TextView).getText())) return view
        // Scroll assertions need the native host's coordinates, not Compose's
        // protected implementation Views. Rich rendering itself is checked through
        // Compose semantics in TranscriptIntegrationComposeTest.
        if (view is TranscriptRichTextView && view.textBlocks().contains(label)) return view
        if (view is TranscriptPanelView && view.textBlocks().contains(label)) return view
        if (view is TranscriptActionView && view.text() == label) return view
        if (view is TranscriptPromptView && view.textBlocks().contains(label)) return view
        if (view is TranscriptHandoffView && view.textBlocks().contains(label)) return view
        if (view is ToolCardView && view.textBlocks().contains(label)) return view
        if (view is ConversationActivityView && view.textBlocks().contains(label)) return view
        if (view is ConnectionHeaderView && view.textBlocks().contains(label)) return view
        if (view is InfrastructureView && view.textBlocks().contains(label)) return view
        if (view is HeaderProjectIdentityView && view.textBlocks().contains(label)) return view
        if (view is HeaderTitleView && view.textBlocks().contains(label)) return view
        if (view is PhaseSelectorView && view.textBlocks().contains(label)) return view
        if (view is ConversationActionView && view.textBlocks().contains(label)) return view
        if (view is WorkCardView && view.textBlocks().contains(label)) return view
        if (view is NavigationRowView && view.textBlocks().contains(label)) return view
        if (view is CollectionContent && view.textBlocks().contains(label)) return view
        if (view is NavigationActionView && view.label == label) return view
        if (view is TranscriptNoticeView && view.textBlocks().contains(label)) return view
        if (view is ViewGroup) for (i in 0..<view.getChildCount()) {
            val found = findLabel(view.getChildAt(i), label)
            if (found != null) return found
        }
        return null
    }

    protected fun assertLabel(label: String) {
        if (compose.hasText(label)) return
        instrument.runOnMainSync(Runnable {
            assertTrue(
                "Missing visible label: " + label,
                hasLabel(activity.getWindow().getDecorView(), label)
            )
        })
    }

    protected fun waitLabel(label: String): View {
        val deadline = System.nanoTime() + 20000000000L
        while (System.nanoTime() < deadline) {
            val found = arrayOfNulls<View>(1)
            instrument.runOnMainSync(Runnable {
                found[0] = findLabel(activity.getWindow().getDecorView(), label)
            })
            found[0]?.let { return it }
            Thread.sleep(50)
        }
        throw AssertionError("Missing visible label: " + label)
    }

    protected fun findLogLine(view: View, fragment: String): TextView? {
        if (!view.isShown()) return null
        if (view is TextView && view.getTypeface() === Typeface.MONOSPACE && view.getText()
                .toString().contains(fragment)
        ) return view
        if (view is ViewGroup) for (i in 0..<view.getChildCount()) {
            val match = findLogLine(view.getChildAt(i), fragment)
            if (match != null) return match
        }
        return null
    }

    protected fun waitLogLine(fragment: String): TextView {
        val deadline = SystemClock.uptimeMillis() + 16000
        do {
            val found = arrayOfNulls<TextView>(1)
            instrument.runOnMainSync(Runnable {
                found[0] = findLogLine(activity.getWindow().getDecorView(), fragment)
            })
            found[0]?.let { return it }
            Thread.sleep(50)
        } while (SystemClock.uptimeMillis() < deadline)
        throw AssertionError("Missing log line: " + fragment)
    }

    protected fun fill(hint: String, text: String) {
        if (hint == "Intents durchsuchen …") {
            compose.replaceNamedInput(hint, text)
            compose.submitNamedInput(hint)
            return
        }
        if (hint == "Factory-Adresse (HTTPS)" || hint == "Zugangsschlüssel") {
            compose.openLogin()
            compose.replaceNamedInput(hint, text)
            return
        }
        if ("OpenCode-Prompt" == hint) {
            compose.replaceInput(text)
            return
        }
        if ("Was soll bearbeitet werden?" == hint) {
            compose.replaceIntentInput(text)
            return
        }
        val deadline = SystemClock.uptimeMillis() + 20000
        do {
            val found = arrayOf<View?>(null)
            instrument.runOnMainSync(Runnable {
                found[0] = find(activity.getWindow().getDecorView(), hint, true)
            })
            if (found[0] is EditText) {
                instrument.runOnMainSync(Runnable { (found[0] as EditText).setText(text) })
                return
            }
            if (compose.hasEditable(hint)) {
                compose.replaceNamedInput(hint, text)
                return
            }
            Thread.sleep(50)
        } while (SystemClock.uptimeMillis() < deadline)
        fail("Missing editable field: " + hint)
    }

    protected fun spinner(view: View?): Spinner? {
        if (view is Spinner) return view as Spinner
        if (view is ViewGroup) {
            val group = view as ViewGroup
            for (i in 0..<group.getChildCount()) {
                val found = spinner(group.getChildAt(i))
                if (found != null) return found
            }
        }
        return null
    }

    protected fun selectProject(chooser: String, project: String) {
        compose.assertProjectChooserLabel(
            if (chooser.contains(" · ")) chooser.substring(
                chooser.indexOf(
                    " · "
                ) + 3
            ) else chooser
        )
        compose.selectProject(project)
        compose.waitForProjectPopupClosed()
    }

    protected fun dialogNode(label: String): AccessibilityNodeInfo {
        val automation = instrument.getUiAutomation()
        val deadline = System.nanoTime() + 5000000000L
        while (System.nanoTime() < deadline) {
            val root = automation.getRootInActiveWindow()
            if (root != null) for (node in root.findAccessibilityNodeInfosByText(label)) {
                if (label.equals(
                        node.getText().toString(),
                        ignoreCase = true
                    ) || label.contentEquals(if (node.getContentDescription() == null) "" else node.getContentDescription())
                ) return node
            }
            Thread.sleep(50)
        }
        throw AssertionError("Missing dialog control: " + label)
    }

    protected fun openAndDismissCompactIntentDeleteDialog() {
        click("Intent löschen")
        dialogNode("Löschen")
        assertCompactConfirmationBounds()
        assertTrue(dialogNode("Zurück").performAction(AccessibilityNodeInfo.ACTION_CLICK))
    }

    protected fun assertCompactConfirmationBounds() {
        val bounds = Rect()
        instrument.getUiAutomation().getRootInActiveWindow().getBoundsInScreen(bounds)
        val display = activity.getResources().getDisplayMetrics()
        assertTrue(
            "Confirmation must remain compact: " + bounds,
            bounds.height() < display.heightPixels / 2
        )
        assertTrue(
            "Confirmation must have side margins: " + bounds,
            bounds.width() < display.widthPixels
        )
    }

    protected fun waitForProjectPause(endpoint: String, key: String?, paused: Boolean) {
        val api = Api(endpoint, key)
        val deadline = System.nanoTime() + 5000000000L
        while (System.nanoTime() < deadline) {
            if (api.view(JSONObject().put("view", "metadata")).snapshot.getJSONArray("projects")
                    .getJSONObject(0).optBoolean("paused") == paused
            ) return
            Thread.sleep(50)
        }
        fail("Project pause state not updated")
    }

    protected fun chooseLogSource(option: String?, selected: String) {
        compose.clickAction("Log-Komponente")
        compose.clickText(selected)
        compose.waitForText(selected)
        instrument.waitForIdleSync()
    }

    protected fun assertNoLogLine(fragment: String) {
        compose.assertNoTextContaining(fragment)
    }

    protected val SNAPSHOT: String = "POST " + Api.VIEW_PATH

    protected val PROJECT: String = "/v1/projects/demo"

    protected val NOTICES: String = "GET /v1/notifications"

    protected val MARK_READ: String = "POST /v1/notifications/read"

    protected val ARCHIVE: String = "GET /v1/commands/run/archive?after="

    protected fun demo(paused: Boolean): JSONObject {
        return JSONObject(
            "{\"id\":\"demo\",\"name\":\"Testprojekt\",\"revision\":1,"
                    + "\"repository\":\"factory:managed\",\"base_branch\":\"main\"}"
        ).put("paused", paused)
    }

    protected fun snapshot(paused: Boolean): String {
        return JSONObject(
            ("{\"streams\":[{\"id\":\"stream\",\"project_id\":\"demo\",\"goal\":\"Testsession\"}],"
                    + "\"commands\":[{\"id\":\"run\",\"stream_id\":\"stream\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}],"
                    + "\"tickets\":[{\"id\":\"intent\",\"project_id\":\"demo\",\"status\":\"backlog\",\"prompt\":\"Testintent\",\"intent_title\":\"Testintent\"}]}")
        )
            .put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
            .put("projects", JSONArray().put(demo(paused))).toString()
    }

    protected fun questionToolFixture(): JSONObject {
        return JSONObject(
            """
            {"id":"tool-question","command_id":"run","state":"pending","revision":1,"external":{"kind":"form",
              "payload":{"title":"Questions","metadata":{"kind":"question","tool":{"messageID":"tool","id":"call"}},
                "fields":[{"key":"q0","type":"string","description":"Wie soll es weitergehen?","custom":true,
                  "options":[{"value":"yes","label":"Zeitnah umsetzen"},{"value":"no","label":"Nicht umsetzen"}]}]}}}
            
            """.trimIndent()
        )
    }

    protected fun <T : View?> ancestor(view: View?, type: Class<T>): T? {
        var current = view
        while (current != null) {
            if (type.isInstance(current)) return type.cast(current)
                current = current.parent as? View
        }
        throw AssertionError("Missing parent: " + type.getSimpleName())
    }

    protected fun assertOverflowRows(first: TextView, second: TextView) {
        assertSame(first.getParent(), second.getParent())
        assertEquals(first.getWidth().toLong(), second.getWidth().toLong())
        assertEquals(first.getBottom().toLong(), second.getTop().toLong())
        assertTrue(first.getHeight() >= FactoryStyle.dp(first.getContext(), 48))
        assertTrue((first.getGravity() and Gravity.START) == Gravity.START)
        assertFalse(first is Button)
        val visible = Rect()
        assertTrue(second.getLocalVisibleRect(visible))
        assertEquals(second.getWidth().toLong(), visible.width().toLong())
        assertEquals(second.getHeight().toLong(), visible.height().toLong())
    }

    protected fun archiveReply(next: Long, hasEntry: Boolean): String {
        return "{\"status\":{\"revision\":7,\"final_scan_complete\":true},\"next_after\":" + next + ",\"entries\":" + (if (hasEntry) "[{}]" else "[]") + "}"
    }

    protected fun conversationEntry(
        id: String?,
        sequence: Long,
        created: Long,
        text: String?
    ): JSONObject {
        return JSONObject().put("sequence", sequence).put(
            "message", JSONObject().put("id", id).put("type", "assistant")
                .put("text", text).put("time", JSONObject().put("created", created))
        )
    }

    protected fun completedHistory(text: String?): String {
        return JSONObject().put("next_after", 1).put("latest_sequence", 1)
            .put("status", JSONObject().put("final_scan_complete", true))
            .put("entries", JSONArray().put(conversationEntry("result", 1, 1, text))).toString()
    }

    protected fun replyConversationEntry(factory: DelayedFactory, window: String?, sequence: Int) {
        factory.reply(
            window + "&after=" + sequence, 200, JSONObject().put("next_after", sequence)
                .put("entries", JSONArray()).toString()
        )
        factory.reply(
            window + "&after=" + (sequence - 1), 200, JSONObject().put("next_after", sequence)
                .put(
                    "entries",
                    JSONArray().put(
                        conversationEntry(
                            "row-" + sequence,
                            sequence.toLong(),
                            sequence.toLong(),
                            "Antwort " + sequence
                        )
                    )
                ).toString()
        )
    }

    protected fun labelPosition(view: View?, text: String): Int {
        if (view is TextView && text.contentEquals(view.getText())) {
            val point = IntArray(2)
            view.getLocationOnScreen(point)
            return point[1]
        }
        if (view is ViewGroup) for (i in 0..<view.getChildCount()) {
            val y = labelPosition(view.getChildAt(i), text)
            if (y != Int.Companion.MIN_VALUE) return y
        }
        return Int.Companion.MIN_VALUE
    }

    protected fun assertSingleLinePromptCentered(prompt: EditText) {
        val layout = prompt.getLayout()
        assertEquals(1, layout.getLineCount().toLong())
        val top = prompt.getBaseline() - layout.getLineBaseline(0)
        val bottom = prompt.getHeight() - top - layout.getHeight()
        assertTrue(
            "Uneven prompt insets: top=" + top + ", bottom=" + bottom,
            kotlin.math.abs(top - bottom) <= 1
        )
    }

    protected fun hasVisibleTooltipText(view: View, text: String): Boolean {
        if (!view.isShown()) return false
        if (view is TextView && text.contentEquals(view.getText())) return true
        if (view is ViewGroup) {
            for (i in 0..<view.getChildCount()) if (hasVisibleTooltipText(
                    view.getChildAt(i),
                    text
                )
            ) return true
        }
        return false
    }

    protected fun logEvent(
        sequence: Int,
        kind: String?,
        item: String?,
        runner: String?,
        state: String?
    ): String {
        return JSONObject().put("sequence", sequence).put("created_unix_ms", sequence * 60000L)
            .put("kind", kind)
            .put("aggregate_id", item).put(
                "payload", JSONObject().put("kind", "run_agent").put("state", state)
                    .put("runner_id", runner)
                    .put("agent_progress", JSONObject().put("phase", "starting"))
            ).toString()
    }
}
