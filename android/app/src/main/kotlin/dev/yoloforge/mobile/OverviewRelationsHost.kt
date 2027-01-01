package dev.yoloforge.mobile

import android.view.View
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.ComposeView
import org.json.JSONObject

internal fun overviewRelationIntents(
    flow: IntentFlow,
    project: String?,
): List<OverviewRelationIntent> =
    (flow.list("tickets") + flow.list("intent_archive_context"))
        .distinctBy { it.optString("id") }
        .filter { it.optString("project_id") == project }
        .map { ticket ->
            OverviewRelationIntent(
                ticket.optString("id"),
                IntentText.title(ticket),
                stringList(ticket, "depends_on"),
                flow.queuedForOrdering(ticket),
                ticket.optInt("priority"),
                ticket.optLong("created_unix_ms"),
            )
        }

/** Geometry/mounting boundary only; selection, relation rules and UI are shared Compose. */
internal class OverviewRelationsHost(
    private val activity: MainActivity,
    private val board: FrameLayout,
    controls: CollectionContent,
) {
    private val flow = activity.intentFlow()
    private val project = activity.projectId
    private val policy =
        flow.list("scheduler_policies").find { it.optString("project_id") == project }
    private val intents = overviewRelationIntents(flow, project)
    private val waiting = OverviewRelations.waiting(intents, stringList(policy, "intent_order"))
    private var selected by mutableStateOf<String?>(null)
    private var bounds by mutableStateOf<Map<String, Rect>>(emptyMap())
    private var visible by mutableStateOf<Set<String>>(emptySet())
    private val labels =
        OverviewRelationsLabels(
            activity.getString(R.string.overview_relations_prerequisite),
            activity.getString(R.string.overview_relations_dependent),
            activity.getString(R.string.overview_relations_outside),
            activity.getString(R.string.overview_order_up),
            activity.getString(R.string.overview_order_down),
            activity.getString(R.string.overview_relations_close),
        )

    init {
        board.tag = this
        controls.show(emptyList()) {
            OverviewRelationsControls(
                intents,
                selected,
                waiting,
                visible,
                activity.online && policy != null,
                labels,
                move = { id, before ->
                    activity.write(
                        "POST",
                        "/v1/projects/$project/intent-order",
                        newRequest()
                            .put("expected_revision", policy!!.getLong("revision"))
                            .put("intent", id)
                            .put("before", before ?: JSONObject.NULL),
                    )
                },
                close = { selected = null },
            )
        }
        board.addView(
            ComposeView(activity).apply {
                setContent { YoloTheme { OverviewRelationsCanvas(intents, selected, bounds) } }
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            FrameLayout.LayoutParams(-1, -1),
        )
        val listener =
            ViewTreeObserver.OnPreDrawListener {
                val origin = IntArray(2)
                board.getLocationInWindow(origin)
                val geometry =
                    intents
                        .mapNotNull { intent ->
                            val view =
                                board.findViewWithTag<View>("intent-relation-${intent.id}")
                                    ?: return@mapNotNull null
                            val location = IntArray(2)
                            view.getLocationInWindow(location)
                            val left = (location[0] - origin[0]).toFloat()
                            val top = (location[1] - origin[1]).toFloat()
                            intent.id to Rect(left, top, left + view.width, top + view.height)
                        }
                        .toMap()
                val viewport = Rect(0f, 0f, board.width.toFloat(), board.height.toFloat())
                bounds = geometry
                visible = geometry.filterValues { OverviewRelations.visible(it, viewport) }.keys
                true
            }
        board.viewTreeObserver.addOnPreDrawListener(listener)
        board.addOnAttachStateChangeListener(
            object : View.OnAttachStateChangeListener {
                override fun onViewAttachedToWindow(view: View) {}

                override fun onViewDetachedFromWindow(view: View) {
                    if (board.viewTreeObserver.isAlive)
                        board.viewTreeObserver.removeOnPreDrawListener(listener)
                }
            }
        )
    }

    fun select(id: String) {
        selected = id
    }
}

internal fun selectOverviewRelation(view: View, id: String) {
    var ancestor: View? = view
    while (ancestor != null) {
        (ancestor.tag as? OverviewRelationsHost)?.let {
            it.select(id)
            return
        }
        ancestor = ancestor.parent as? View
    }
}

internal fun stringList(value: JSONObject?, key: String): List<String> {
    val array = value?.optJSONArray(key) ?: return emptyList()
    return (0 until array.length()).map { array.optString(it) }
}

internal fun IntentFlow.queuedForOrdering(ticket: JSONObject): Boolean {
    val state = IntentFlow.state(ticket)
    return !ticket.optBoolean("draft") &&
        ticket.optString("status") !in listOf("dispatch_preparing", "dispatching") &&
        IntentFlow.field(ticket, "execution_command").isEmpty() &&
        state.column == "Orchestrator" &&
        state.lifecycle in listOf("backlog", "ready") &&
        list("streams").none { ticket.optString("id") in stringList(it, "ticket_ids") }
}
