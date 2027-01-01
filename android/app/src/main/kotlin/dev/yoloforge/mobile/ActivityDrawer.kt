package dev.yoloforge.mobile

import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import kotlin.math.max
import kotlin.math.min

internal fun MainActivity.openFlyout() {
    if (flyout != null) return
    backNavigation.drawer(true)
    flyout = FrameLayout(this)
    flyout!!.setBackgroundColor(-0x67000000)
    flyout!!.setOnClickListener { dismissFlyout() }
    frame.addView(flyout, FrameLayout.LayoutParams(-1, -1))
    surface.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    // The native overlay and scroll viewport are placement/input boundaries only.
    val scroll =
        ScrollView(this).apply {
            setBackgroundColor(FactoryStyle.SHELL)
            isFillViewport = true
            isClickable = true
        }
    var width = frame.width - frame.paddingLeft - frame.paddingRight
    if (width <= 0) width = dp(resources.configuration.screenWidthDp)
    val drawerWidth = min(dp(360), max(dp(160), width - dp(32)))
    flyout!!.addView(scroll, FrameLayout.LayoutParams(drawerWidth, -1, Gravity.START))
    scroll.translationX =
        (if (frame.layoutDirection == View.LAYOUT_DIRECTION_RTL) drawerWidth else -drawerWidth)
            .toFloat()
    flyout!!.alpha = 0f
    scroll.animate().translationX(0f).setDuration(220).start()
    flyout!!.animate().alpha(1f).setDuration(220).start()
    val rows =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(14), dp(16), dp(14))
        }
    scroll.addView(rows)
    connectionHeader = ConnectionHeaderView(this)
    rows.addView(connectionHeader, LinearLayout.LayoutParams(-1, -2))
    renderConnectionHeader()
    refreshProjectSync()
    if (online && snapshot != null)
        try {
            val client = api()
            infrastructureObservations.open(client.base, snapshot)
        } catch (ignored: Exception) {}
    if (snapshot == null) {
        drawerFooter(rows)
        return
    }
    sectionLabel(rows, "PROJEKT")
    val project = find("projects", projectId)
    val projectBlocker = if (project == null) "Wähle zuerst ein Projekt aus." else null
    if (array("projects").length() == 0) {
        collectionContent(rows, listOf("Projekt anlegen")) {
            ActionHelp("Projekt anlegen", if (online) null else "Keine Verbindung zur Factory.") {
                androidx.compose.material3.Button(
                    onClick = { administration.navigate { projectEditor(null) } },
                    shape = FactoryControlShape,
                    enabled = online,
                ) {
                    androidx.compose.material3.Text("Projekt anlegen")
                }
            }
        }
    } else {
        val controls = LinearLayout(this)
        controls.gravity = Gravity.CENTER_VERTICAL
        controls.addView(projectChooser(project, scroll), LinearLayout.LayoutParams(0, -2, 1f))
        controls.addView(
            ProjectFactoryMenuView(this).apply {
                tag = "project-factory-menu"
                fun currentProject() =
                    if (projectId == project?.optString("id")) find("projects", projectId) else null
                fun update() {
                    val current = currentProject()
                    state =
                        ProjectFactoryMenuState(
                            current != null,
                            current?.optBoolean("paused") == true,
                            online,
                        )
                }
                update()
                beforeOpen = {
                    if (flyoutClosing || !isAttachedToWindow) false
                    else {
                        scroll.animate().cancel()
                        scroll.translationX = 0f
                        update()
                        true
                    }
                }
                pause = { currentProject()?.let { toggleProjectPause(it) } }
                usage = { currentProject()?.let { administration.navigate { projectUsage(it) } } }
                settings = {
                    currentProject()?.let {
                        closeFlyout()
                        administration.navigate { administrationSettings(it) }
                    }
                }
            },
            LinearLayout.LayoutParams(-2, -2),
        )
        rows.addView(controls, LinearLayout.LayoutParams(-1, -2))
    }
    val flow = intentFlow()
    val selected = if (backNavigation.hasDetail()) null else section
    directsMenuRow =
        navigationRow(
                rows,
                R.drawable.ic_terminal_window,
                "Chats",
                selected == Section.SESSIONS,
                0,
                FactoryStyle.BLUE,
            ) {
                sessionList()
            }
            .apply { item = item.copy(blocked = projectBlocker) }
    navigationAddButton(
        directsMenuRow!!,
        "+ Chat",
        if (!online) "Keine Verbindung zur Factory."
        else if (project == null) "Kein Projekt ausgewählt" else null,
    ) {
        createDirect()
    }
    intentsMenuRow =
        navigationRow(
                rows,
                R.drawable.ic_list_checks,
                "Intents",
                selected == Section.INTENTS,
                0,
                FactoryStyle.BLUE,
            ) {
                project()
            }
            .apply { item = item.copy(blocked = projectBlocker) }
    navigationAddButton(intentsMenuRow!!, "+ Intent", projectBlocker) { compose() }
    renderDirectsMenu(loadedView?.navigation)
    renderIntentsMenu(loadedView?.navigation)
    navigationRow(
            rows,
            R.drawable.ic_squares_four,
            "Overview",
            selected == Section.OVERVIEW,
            0,
            FactoryStyle.AMBER,
        ) {
            overview()
        }
        .apply {
            fun updateWaitColor() {
                val attention = if (online) intentFlow().overviewAttention(projectId) else null
                item =
                    item.copy(
                        blocked = projectBlocker,
                        indicator = attention?.icon() ?: 0,
                        indicatorColor = attention?.color ?: FactoryStyle.MUTED,
                        hint = attention?.hint.orEmpty(),
                        working = attention == IntentFlow.OverviewAttention.WORKING,
                    )
            }
            updateWaitColor()
            post(
                object : Runnable {
                    override fun run() {
                        if (!isAttachedToWindow) return
                        updateWaitColor()
                        postDelayed(this, 1000)
                    }
                }
            )
        }
    if (flow.supports("project-releases-v1")) {
        releasesMenuRow =
            navigationRow(
                    rows,
                    R.drawable.ic_package,
                    "Releases",
                    selected == Section.RELEASES,
                    0,
                    FactoryStyle.AMBER,
                ) {
                    releases()
                }
                .apply { item = item.copy(blocked = projectBlocker) }
        releaseMenuRunning = false
    }
    syncMenuRow =
        navigationRow(
                rows,
                R.drawable.ic_arrows_clockwise,
                "Synchronisierung",
                selected == Section.SYNC,
                0,
                FactoryStyle.AMBER,
            ) {
                projectSync()
            }
            .apply { item = item.copy(blocked = projectBlocker) }
    if (project != null) {
        renderSyncIndicator()
        refreshProjectSync()
    }
    agentsMenuRow =
        navigationRow(
                rows,
                R.drawable.ic_robot,
                "Agenten",
                selected == Section.ACTIVITY,
                0,
                FactoryStyle.BLUE,
            ) {
                projectAgents()
            }
            .apply { item = item.copy(blocked = projectBlocker) }
    renderAgentCount(loadedView?.navigation)
    if (project != null) {
        refreshProjectMenu(agentsMenuRow!!, projectId)
    }
    sectionLabel(rows, "FACTORY", separated = true)
    navigationRow(rows, R.drawable.ic_gear, getString(R.string.administration_factory), false, 0) {
        administration.section = null
        administration.current = null
        administrationSettings()
    }
    navigationRow(
        rows,
        R.drawable.ic_hard_drives,
        "Infrastructure",
        selected == Section.INFRASTRUCTURE,
        0,
    ) {
        infrastructure()
    }
    navigationRow(rows, R.drawable.ic_chart_line, "Log", selected == Section.LOG, 0) { showLog() }
    sectionLabel(rows, "AI PROVIDER", separated = true)
    providerUsageMenuRows =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPaddingRelative(dp(13), 0, dp(10), 0)
        }
    rows.addView(providerUsageMenuRows, LinearLayout.LayoutParams(-1, -2))
    renderProviderUsage()
    sectionLabel(rows, "APP", separated = true)
    navigationRow(rows, R.drawable.ic_gear, "App-Einstellungen", false, 0) { appSettings() }
    drawerFooter(rows)
}

internal fun MainActivity.navigationAddButton(
    row: NavigationRowView,
    label: String?,
    blocked: String?,
    action: () -> Unit,
) {
    row.item = row.item.copy(addLabel = label, addBlocked = blocked)
    row.add = {
        closeFlyout()
        administration.navigate(action)
    }
}
