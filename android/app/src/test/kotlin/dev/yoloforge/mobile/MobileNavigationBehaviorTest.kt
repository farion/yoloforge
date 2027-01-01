package dev.yoloforge.mobile

import android.os.Looper
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.children
import androidx.core.view.descendants
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "de")
class MobileNavigationBehaviorTest {
    private val activity =
        Robolectric.buildActivity(MainActivity::class.java).get().apply {
            vault = Vault(this)
            conversationModel = ConversationViewModel(androidx.lifecycle.SavedStateHandle())
            online = false
            val data =
                JSONObject().put("server_capabilities", JSONArray().put(IntentState.CAPABILITY))
            loadedView = ApiView(JSONObject().put("snapshot", data), JSONObject())
            frame = FrameLayout(this)
            surface = LinearLayout(this)
            page = column()
            pageBody = ConversationViewport(this)
        }

    private fun conversation() =
        ActivityConversation(activity, null, "chat", null, LinearLayout(activity), false)

    @Test
    fun manualSessionHandoffLivesOutsideTheTranscriptAndDisappearsDuringDelivery() {
        activity.online = true
        activity.screenHeading = HeaderTitleView(activity)
        val run =
            JSONObject(
                """{"id":"run","state":"succeeded","kind":"run_agent",
            "result":{"agent":{"phase":"succeeded","summary":"[yoloforge:publication-prepared]"}}}"""
            )
        val snapshot = requireNotNull(activity.snapshot)
        snapshot.put("commands", JSONArray().put(run))
        snapshot.put("manual_sessions", JSONArray().put("run"))
        val flow = activity.intentFlow()
        val live = ActivityConversation(activity, "run", null, null, activity.column(), false)
        live.info = activity.column()
        live.titleStatus = PhaseStatusState()
        live.update(flow, run, null, null)
        val link = requireNotNull(live.handoffLink)
        assertSame(activity.surface, link.parent)
        assertEquals(View.VISIBLE, link.visibility)
        activity.deliveryInFlight = true
        live.update(flow, run, null, null)
        assertEquals(View.GONE, link.visibility)
        activity.deliveryInFlight = false
        live.update(flow, run, null, null)
        assertEquals(View.VISIBLE, link.visibility)
        activity.online = false
        live.update(flow, run, null, null)
        assertEquals(View.GONE, link.visibility)
    }

    @Test
    fun keyboardAndSystemInsetsAreAppliedOnceAndRestoreOriginalSpacing() {
        val frame = activity.frame
        frame.setPadding(1, 2, 3, 4)
        ActivityContainer.applyInsets(frame)
        val bars =
            WindowInsetsCompat.Builder()
                .setInsets(WindowInsetsCompat.Type.systemBars(), Insets.of(5, 6, 7, 8))
                .build()
        val keyboard =
            WindowInsetsCompat.Builder(bars)
                .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, 200))
                .build()
        repeat(2) {
            ViewCompat.dispatchApplyWindowInsets(frame, keyboard)
            assertEquals(204, frame.paddingBottom)
        }
        ViewCompat.dispatchApplyWindowInsets(frame, bars)
        assertEquals(12, frame.paddingBottom)
        assertEquals(8, frame.paddingTop)
    }

    @Test
    fun drawerHasOneAgentEntry() {
        activity.backNavigation = ActivityBackNavigation(activity) {}
        activity.openFlyout()
        val agents =
            requireNotNull(activity.flyout)
                .descendants
                .filterIsInstance<NavigationRowView>()
                .filter { it.item.title == "Agenten" }
                .single()
        assertSame(activity.agentsMenuRow, agents)
    }

    @Test
    fun chatAndIntentCreationKeepDistinctIconsAndDispatchOnlyTheirOwnAction() {
        val header = ActivityHeader(activity)
        val calls = mutableListOf<String>()
        val actions =
            object : ActivityHeader.Actions {
                override fun navigation() = error("unexpected navigation")

                override fun refresh() = error("unexpected refresh")

                override fun createChat() {
                    calls.add("chat")
                }

                override fun createIntent() {
                    calls.add("intent")
                }
            }
        fun create(title: String): NavigationActionView {
            header.bind(
                title,
                false,
                ActivityHeaderActions.forScreen(title, true, true, false),
                null,
                actions,
            )
            return header.children.filterIsInstance<NavigationActionView>().last()
        }
        val chat = create("Chats")
        assertEquals("Neuer Chat", chat.label)
        assertEquals(R.drawable.ic_chat_circle_text, chat.icon)
        assertTrue(calls.isEmpty())
        chat.action()
        val intent = create("Intents")
        assertEquals("Neuer Intent", intent.label)
        assertEquals(R.drawable.ic_plus, intent.icon)
        assertEquals(listOf("chat"), calls)
        intent.action()
        assertEquals(listOf("chat", "intent"), calls)
    }

    @Test
    fun sessionHeadersOmitLocalCheckoutAndKeepLateActionsBeforeOverflow() {
        val header = LinearLayout(activity)
        val live = conversation()
        activity.bindSessionMenu(header, live)
        activity.newChatHeader(header)
        val buttons = header.children.filterIsInstance<NavigationActionView>().toList()
        assertEquals(
            listOf(R.drawable.ic_chart_line, R.drawable.ic_robot, R.drawable.ic_dots_three),
            buttons.map { it.icon },
        )
        assertNotNull(buttons[0].blocked)
        assertEquals("Neuer Chat", buttons[1].label)
        assertNotNull(buttons[1].blocked)

        header.removeAllViews()
        live.ticket = JSONObject().put("id", "task")
        activity.bindSessionMenu(header, live)
        assertEquals(
            listOf(R.drawable.ic_dots_three),
            header.children.filterIsInstance<NavigationActionView>().map { it.icon }.toList(),
        )
    }

    @Test
    fun transportCompletionReleasesTheCachedEditorWithoutCredentialsOrSnapshotReload() {
        val live = conversation()
        val editor =
            SessionEditor(
                activity,
                "weiter",
                "draft",
                "chat",
                null,
                mutableListOf(),
                mutableListOf(),
                { _, _, _, _ -> },
                {},
                { _, _ -> },
                { _, _ -> },
                { false },
            )
        live.editor = editor
        live.showNormalEditor = true
        activity.liveConversation = live
        val original = activity.loadedView
        activity.deliver(null, false)
        assertTrue(activity.deliveryInFlight)
        live.refreshPromptAvailability()
        assertFalse(editor.sendEnabled())

        // The FIFO fence observes completion even when the pending record has already gone.
        val finished = CountDownLatch(1)
        assertTrue(FactoryOperations.mutations.submit({ throw it }) { finished.countDown() })
        assertTrue(finished.await(5, TimeUnit.SECONDS))
        shadowOf(Looper.getMainLooper()).idle()
        assertFalse(activity.deliveryInFlight)
        assertTrue(editor.sendEnabled())
        assertSame(original, activity.loadedView)
        assertEquals("weiter", editor.text())
        live.normalEditorBlocker = "Session beendet"
        live.refreshPromptAvailability()
        assertFalse(editor.sendEnabled())
        live.showNormalEditor = false
        live.refreshPromptAvailability()
        assertEquals(View.GONE, editor.container.visibility)
    }

    @Test
    fun lanePluralUsesActualCountAndWaitingCountIndependentlyOfCapacity() {
        val lane = OverviewLane(activity, "Review", R.drawable.ic_pulse, false, false)
        fun caption() =
            lane.descendants.filterIsInstance<CollectionContent>().single().textBlocks().single()
        lane.setCount(1, 4)
        assertEquals("Review (1 Intent) · Limit 4", caption())
        lane.setCount(2, 1)
        assertEquals("Review (2 Intents) · Limit 1", caption())
        lane.setCapacity(2, 4, 1)
        assertEquals("Review (2/4) · 1 Intent wartet auf freien Platz", caption())
        lane.setCapacity(1, 4, 3)
        assertEquals("Review (1/4) · 3 Intents warten auf freien Platz", caption())
        lane.setCapacity(0, 4, 0)
        assertEquals("Review (0/4) · 0 Intents warten auf freien Platz", caption())
    }

    @Test
    @Config(qualifiers = "en")
    fun capacityCaptionNamesTheSlotQueueInEnglish() {
        val lane = OverviewLane(activity, "Implementer", R.drawable.ic_pulse, false, false)
        lane.setCapacity(1, 1, 3)
        assertEquals(
            "Implementer (1/1) · 3 Intents waiting for a free slot",
            lane.descendants.filterIsInstance<CollectionContent>().single().textBlocks().single(),
        )
    }

    @Test
    fun laneAddsOnlyVisibleCardsInOrderAndOnlyOffersExpansionAboveTwenty() {
        val lane = OverviewLane(activity, "Review", R.drawable.ic_pulse, false, false)
        fun render(count: Int, expanded: Boolean, expectedShown: Int, action: String?) {
            val added = mutableListOf<Int>()
            lane.setCards(count, expanded, added::add) { error("Rendering must not toggle") }
            assertEquals((0 until expectedShown).toList(), added)
            assertEquals(
                listOfNotNull(action),
                lane.cards.descendants
                    .filterIsInstance<CollectionContent>()
                    .flatMap { it.textBlocks() }
                    .toList(),
            )
        }
        render(0, false, 0, null)
        render(20, false, 20, null)
        render(20, true, 20, null)
        render(
            23,
            false,
            20,
            activity.resources.getQuantityString(R.plurals.overview_more_intents, 3, 3),
        )
        render(23, true, 23, activity.getString(R.string.overview_show_less))
    }

    @Test
    fun sectionMenuShowsOnlyTheRoleAndRunNumberEvenForDatedCommands() {
        val commands =
            listOf("merger", "reviewer", "merger", "reviewer", "merger").mapIndexed { i, role ->
                JSONObject(
                    """{"id":"run$i","agent_spec":{"role":"$role"},"created_unix_ms":1710000000000}"""
                )
            }
        val labels = activity.intentHistorySectionLabels(commands)
        assertEquals("Reviewer · Lauf 2", labels["run3"])
        assertEquals("Agent Merge · Lauf 3", labels["run4"])
    }
}
