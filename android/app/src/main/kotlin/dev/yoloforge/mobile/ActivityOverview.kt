package dev.yoloforge.mobile

import android.view.View
import android.view.View.OnLayoutChangeListener
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.viewpager.widget.PagerAdapter
import androidx.viewpager.widget.ViewPager
import androidx.viewpager.widget.ViewPager.SimpleOnPageChangeListener
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentFlow.MilestoneStatus
import dev.yoloforge.mobile.MainActivity.Companion.OVERVIEW_ICONS
import dev.yoloforge.mobile.MainActivity.Companion.OVERVIEW_STAGES
import dev.yoloforge.mobile.MainActivity.OverviewTarget
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.TranscriptAnchors.offset
import org.json.JSONObject

internal fun MainActivity.overview(
    reopenMenu: Boolean = false,
    previous: OverviewMotion.Snapshot? = null,
) {
    try {
        renderOverview(reopenMenu, previous)
    } finally {
        previous?.release()
    }
}

private fun MainActivity.renderOverview(reopenMenu: Boolean, previous: OverviewMotion.Snapshot?) {
    if (showEmptyProjectPage()) return
    section = Section.OVERVIEW
    if (projectId == null) {
        viewQuery = JSONObject()
        viewKey = ""
        sectionScreen("Overview")
        collectionContent(labels = listOf("Wähle im Menü ein Projekt aus.")) {
            CollectionMessage("Wähle im Menü ein Projekt aus.")
        }
        return
    }
    if (!scopedView("overview", "", "", false, "active", { overview(reopenMenu) })) return
    val header = sectionScreen("Overview", false, find("projects", projectId))
    newChatHeader(header)
    if (reopenMenu) frame.post { if ("Overview" == screenTitle) openFlyout() }
    val projectMetadata = IntentFlow.child(loadedView?.projectPicker, projectId)
    if (
        projectMetadata != null &&
            !projectMetadata.isNull("validation_script") &&
            !projectMetadata.optBoolean("validation_script", true)
    ) {
        val message = getString(R.string.overview_missing_validation)
        val action = getString(R.string.overview_create_validation)
        collectionContent(labels = listOf(message, action)) {
            OverviewValidationNotice(message, action) { createDirect() }
        }
    }
    val count: Int = OVERVIEW_STAGES.size
    val lanes: Array<OverviewLane?> = arrayOfNulls<OverviewLane>(count)
    overviewScrolls = arrayOfNulls<ScrollView>(count)
    val board = FrameLayout(this)
    val motion = OverviewMotion(board, count)
    overviewMotion = motion
    val pager: ViewPager =
        object : ViewPager(this) {
            override fun requestDisallowInterceptTouchEvent(disallow: Boolean) {
                // A lane may still be flinging when the next gesture starts. Let the pager
                // classify the new gesture: ViewPager already leaves vertical drags to the lane.
                super.requestDisallowInterceptTouchEvent(false)
            }
        }
    pager.setId(View.generateViewId())
    pager.setOffscreenPageLimit(count - 1)
    pager.setOverScrollMode(View.OVER_SCROLL_NEVER)
    pager.setPadding(dp(OverviewLane.PAGE_PEEK), 0, dp(OverviewLane.PAGE_PEEK), 0)
    pager.setClipToPadding(false)
    for (i in 0..<count) {
        val lane = OverviewLane(this, OVERVIEW_STAGES[i], OVERVIEW_ICONS[i], i > 0, i < count - 1)
        lane.tag = "overview-lane-$i"
        val scroll = lane.scroll
        val offset = overviewScrollY!![i]
        if (offset > 0)
            scroll.addOnLayoutChangeListener(
                object : OnLayoutChangeListener {
                    override fun onLayoutChange(
                        view: View?,
                        l: Int,
                        t: Int,
                        r: Int,
                        b: Int,
                        ol: Int,
                        ot: Int,
                        or: Int,
                        ob: Int,
                    ) {
                        scroll.removeOnLayoutChangeListener(this)
                        scroll.scrollTo(0, offset)
                    }
                }
            )
        scroll.setOnScrollChangeListener(
            View.OnScrollChangeListener { view, x, y, oldX, oldY ->
                if (motion.isRunning()) motion.finish()
            }
        )
        lanes[i] = lane
        overviewScrolls!![i] = scroll
    }
    pager.setAdapter(
        object : PagerAdapter() {
            override fun getCount(): Int {
                return count
            }

            override fun isViewFromObject(view: View, item: Any): Boolean {
                return view === item
            }

            override fun instantiateItem(parent: ViewGroup, position: Int): Any {
                parent.addView(lanes[position])
                return requireNotNull(lanes[position])
            }

            override fun destroyItem(parent: ViewGroup, position: Int, item: Any) {
                parent.removeView(item as View?)
            }
        }
    )
    pager.setCurrentItem(overviewStage, false)
    pager.addOnPageChangeListener(
        object : SimpleOnPageChangeListener() {
            override fun onPageSelected(position: Int) {
                overviewStage = position
            }

            override fun onPageScrollStateChanged(state: Int) {
                if (state == ViewPager.SCROLL_STATE_DRAGGING) motion.finish()
            }
        }
    )
    board.addView(pager, FrameLayout.LayoutParams(-1, -1))
    page.addView(board, LinearLayout.LayoutParams(-1, -1))
    val render: () -> Unit = { renderStages(lanes.requireNoNulls(), motion) }
    val menu = navigationIcon(header, R.drawable.ic_dots_three, "Overview-Optionen") {}
    menu.action = { showOverviewOptions(menu, render) }
    val project = projectId
    navigationIcon(
        header,
        R.drawable.ic_plugs_connected,
        "Integrator öffnen",
        if (!online) "Keine Verbindung zur Factory."
        else if (!intentFlow().supports(ProjectAutomation.MERGER_CAPABILITY))
            "Diese Factory-Version unterstützt den Integrator noch nicht."
        else null,
    ) {
        projectMerger(project!!)
    }
    render()
    if (previous != null && !previous.positions!!.isEmpty())
        motion.playFrom(previous, lanes[0]!!.scroll)
}

internal fun MainActivity.showOverviewOptions(anchor: View, render: () -> Unit) {
    OverflowMenu.open(
        anchor,
        { menu ->
            menu.toggle("Aktuellen Session-Text in den Kacheln anzeigen", overviewPreview, null) {
                checked ->
                overviewPreview = checked
                render()
            }
        },
    )
}

internal fun MainActivity.renderStages(columns: Array<OverviewLane>, motion: OverviewMotion) {
    motion.clear()
    overviewTargets.clear()
    val flow = intentFlow()
    val lanes: MutableList<MutableList<JSONObject>> = ArrayList<MutableList<JSONObject>>()
    for (title in OVERVIEW_STAGES) lanes.add(ArrayList<JSONObject>())
    for (t in flow.list("tickets")) {
        if (projectId != t.optString("project_id")) continue
        if (overviewDismissals.hidden(overviewCloseKey(t.optString("id")))) continue
        val stage = flow.stage(t)
        if (stage >= 0) lanes.get(stage).add(t)
    }
    val capacity = OverviewCapacity.from(snapshot, projectId)
    val implementationLimit = find("projects", projectId)?.optInt("max_sessions") ?: 0
    for (i in OVERVIEW_STAGES.indices) {
        val stage = i
        val lane = lanes.get(i)
        flow.sortOverviewLane(i, lane)
        val column = columns[i]
        if (i == IntentFlow.EXECUTION && capacity != null) {
            column.setCapacity(capacity.occupied, capacity.limit, capacity.waiting)
        } else column.setCount(lane.size, if (i == IntentFlow.EXECUTION) implementationLimit else 0)
        for (ticket in lane) motion.track(ticket.optString("id"), stage)
        column.setCards(
            lane.size,
            overviewExpanded!![i],
            { index ->
                val ticket = lane.get(index)
                motion.add(
                    ticket.optString("id"),
                    stage,
                    intentCard(column.cards, flow, ticket, overviewPreview),
                )
                if (overviewDismissals.takeReturn(overviewCloseKey(ticket.optString("id"))))
                    motion.enter(ticket.optString("id"))
            },
            {
                overviewExpanded!![stage] = !overviewExpanded!![stage]
                renderStages(columns, motion)
            },
        )
    }
}

internal fun MainActivity.intentCard(
    list: LinearLayout,
    flow: IntentFlow,
    ticket: JSONObject,
    preview: Boolean,
): View {
    val runnerWait = flow.runnerWaitDescription(ticket)
    val presentationState =
        if (runnerWait != null) IntentState.WaitingRunner else IntentFlow.state(ticket)
    val statusColor =
        if (runnerWait != null)
            if (
                presentationState.presentationStatus(
                    ticket.optLong("state_changed_unix_ms"),
                    System.currentTimeMillis(),
                ) == "waiting"
            )
                FactoryStyle.BLUE
            else FactoryStyle.AMBER
        else IntentFlow.intentColor(ticket)
    val overview = section == Section.OVERVIEW
    val run = flow.currentRun(ticket)
    val command = flow.command(ticket)
    val assigned = if (run != null) run else command
    val runnerId =
        if (flow.bucket(ticket) == IntentFlow.CURRENT) flow.presentationRunnerId(ticket, assigned)
        else flow.cardRunnerId(ticket, assigned)
    val actor = intentRunnerLabel(runnerId)
    var profile = IntentFlow.child(IntentFlow.spec(assigned), "profile")
    if (profile == null)
        profile = IntentFlow.child(flow.find("projects", ticket.optString("project_id")), "profile")
    val model = intentModel(profile, "provider_id")
    val activityRun = flow.overviewActivityRun(ticket)
    val gitCommands = flow.overviewGitCommands(ticket)
    val inlinePreview = preview && (activityRun != null || gitCommands.isNotEmpty())
    val metadata = actor + (if (model.isEmpty()) "" else " · " + model)
    val card = WorkCardView(this)
    val state =
        WorkCard(
            title = IntentText.title(ticket),
            reference = ticketReference(ticket),
            status = flow.status(ticket).orEmpty(),
            color = statusColor,
            intentState = presentationState,
            stateSince = ticket.optLong("state_changed_unix_ms"),
            description =
                TokenTotals.intentTooltip(
                    snapshot,
                    ticket,
                    flow.statusDescription(ticket).orEmpty(),
                ),
            tokens =
                if (overview || IntentFlow.permits(ticket, "accept")) ""
                else TokenTotals.intent(snapshot, ticket),
            acceptanceStats = TokenTotals.acceptanceStats(snapshot, ticket),
            preview =
                if (overview) "" else IntentFlow.listPreview(IntentText.preview(ticket)).orEmpty(),
            metadata = if (runnerWait == null && (!overview || inlinePreview)) metadata else "",
            footer =
                runnerWait
                    ?: if (overview) {
                        if (inlinePreview) "" else metadata
                    } else intentListFooter(ticket),
            wrapFooter = runnerWait != null,
            runner = infrastructureObservations.connections.intent(flow, ticket),
            compact = overview,
            error =
                if (overview) overviewDismissals.error(overviewCloseKey(ticket.optString("id")))
                else null,
            milestones = intentMilestones(IntentFlow.state(ticket), flow.milestoneWorking(ticket)),
            activityRole =
                if (activityRun != null) IntentFlow.runRole(activityRun)
                else if (gitCommands.isNotEmpty()) "Git Merge" else "",
            canAccept = IntentFlow.permits(ticket, "accept"),
            acceptBlocked =
                if (IntentFlow.permits(ticket, "accept"))
                    intentActionBlocker(flow, ticket, IntentAction.Accept)
                else null,
        )
    card.show(
        state,
        {
            if (!overview) openIntentCard(ticket)
            else {
                overviewSession = true
                session(run, ticket, back = { this.overview() })
            }
        },
    ) {
        sendIntentAction(ticket, IntentAction.Accept)
    }
    list.addView(card, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(10) })
    if (inlinePreview) {
        val target = OverviewTarget(card::preview)
        if (activityRun != null) loadOverviewText(flow, activityRun, target)
        else
            target.show(
                gitCommands.map { OpenCodeTranscript.PreviewLine(it, FactoryStyle.MUTED, false) }
            )
    }
    return card
}

internal fun MainActivity.intentMilestones(
    status: IntentState,
    working: Boolean,
): List<WorkMilestone> {
    val icons =
        intArrayOf(
            R.drawable.ic_clock,
            R.drawable.ic_gear_six,
            R.drawable.ic_shield_check,
            R.drawable.ic_plugs_connected,
            R.drawable.ic_check_circle,
        )
    val names =
        intArrayOf(
            R.string.milestone_queued,
            R.string.milestone_implemented,
            R.string.milestone_reviewed,
            R.string.milestone_integrated,
            R.string.milestone_accepted,
        )
    return icons.indices.map { index ->
        val state = IntentFlow.milestoneStatus(status, working, index)
        WorkMilestone(
            icons[index],
            getString(R.string.milestone_summary, getString(names[index]), getString(state.label)),
            state.color,
            online && state == MilestoneStatus.WORKING,
        )
    }
}

internal fun MainActivity.openIntentCard(ticket: JSONObject) {
    if (IntentFlow.state(ticket) == IntentState.Draft) {
        if (online) beginDraftEdit(ticket) else intentDetails(ticket)
        return
    }
    val run = intentFlow().currentRun(ticket)
    // Open the conversation shell locally, even for an archive-only row.
    // Its controller resolves missing executions without blocking navigation.
    session(run, ticket, back = { this.project() })
}

internal fun MainActivity.intentListFooter(ticket: JSONObject): String {
    val attachments =
        ticket.optInt(
            "attachment_count",
            records(ticket.optJSONArray("files")).size + records(ticket.optJSONArray("images")).size,
        )
    val date =
        if (ticket.optLong("created_unix_ms") == 0L) ""
        else " · " + date(ticket.optLong("created_unix_ms"))
    return attachments.toString() + (if (attachments == 1) " Anhang" else " Anhänge") + date
}
