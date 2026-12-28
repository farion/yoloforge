package dev.yoloforge.mobile

import android.os.Build
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import dev.yoloforge.mobile.ActivityHeader.Actions
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.HeaderNavigation.addAction
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.function.Consumer
import org.json.JSONObject

internal fun MainActivity.screen(title: String, scrollContent: Boolean = true) {
    screen(title, scrollContent, null, find("projects", projectId))
}

internal fun MainActivity.sectionScreen(title: String, scrollContent: Boolean = true) {
    sectionScreen(title, scrollContent, find("projects", projectId))
}

internal fun MainActivity.sectionScreen(
    title: String,
    scrollContent: Boolean,
    project: JSONObject?
): LinearLayout {
    val header = screen(title, scrollContent, null, project)
    pageBody!!.setBackground(sectionBackground.drawable(getAssets(), section.artwork))
    return header
}

internal fun MainActivity.screen(title: String, back: Runnable?) {
    screen(title, back, find("projects", projectId))
}

internal fun MainActivity.screen(
    title: String,
    back: Runnable?,
    project: JSONObject?
): LinearLayout {
    return screen(title, true, back, project)
}

internal fun MainActivity.intentScreen(
    title: String,
    back: Runnable?,
    project: JSONObject?
): LinearLayout {
    return screen(title, true, back, project, false)
}

internal fun MainActivity.conversationScreen(
    title: String,
    back: Runnable?,
    project: JSONObject?,
    nextDirect: String? = null
): LinearLayout {
    return screen(title, true, back, project, true, nextDirect = nextDirect)
}

/** Full-screen dialog route: header X and system Back share the exact close action. */
internal fun MainActivity.dialogScreen(
    title: String,
    close: Runnable,
    project: JSONObject? = find("projects", projectId)
): LinearLayout = screen(title, true, close, project, dialog = true)

internal fun MainActivity.screen(
    title: String,
    scrollContent: Boolean,
    back: Runnable?,
    project: JSONObject?,
    conversation: Boolean = false,
    dialog: Boolean = false,
    nextDirect: String? = null
): LinearLayout {
    cancelNavigationLoad()
    projectValuesModel.close()
    intentDetailsModel.close()
    loading(false)
    if (signInAttempt != null) {
        connectionHandler.removeCallbacks(signInAttempt!!)
        signInAttempt = null
    }
    if (mergerTimeline != null) {
        connectionHandler.removeCallbacks(mergerTimeline!!)
        mergerTimeline = null
    }
    if (validationOutput != null) validationOutput!!.dismiss()
    if (nativeScriptOutput != null) nativeScriptOutput!!.dismiss()
    if (toolOutput != null) toolOutput!!.dismiss()
    if (releaseOutput != null) {
        releaseOutput!!.dismiss()
        releaseOutput = null
    }
    releaseList = null
    releaseListProject = null
    chatListShell = null
    intentListShell = null
    agentsPage = null
    newReleaseButton = null
    syncPage = null
    syncPageProject = null
    releaseOverviewFailed = false

    if (liveConversation != null) {
        if (liveConversation!!.directId != nextDirect) leaveUnusedChat(liveConversation!!)
        liveConversation!!.close()
        liveConversation = null
    }
    rememberOverviewScroll()
    overviewScrolls = null
    overviewMotion = null
    if (!mutableListOf<String>(
            "OpenCode",
            "Archiv",
            "Verbinden"
        ).contains(title)
    ) overviewSession = false
    backNavigation.detail(back)
    if ("Verbinden" != title) {
        openTicket = null
        openRun = null
        openDirect = null
        releaseDetail = null
    }
    overviewTargets.clear()
    infrastructureView = null
    runnerWorkView = null
    runnerDetailsId = null
    displayedRunnerWork = null
    runnerDetailsStatus = null
    connectionView = null
    settingsPage = null
    logView = null
    logLoading = false
    inlineDrafts.forEach(Consumer { obj -> obj!!.run() })
    inlineDrafts.clear()
    documents.clearScreenTargets()
    try {
        saveDraft()
    } catch (e: Exception) {
        toast("Entwurf konnte nicht gespeichert werden")
    }
    composing = false
    prompt = null
    editTicket = null
    editToken = null
    editFiles = null
    if (title != "Archiv" && title != "Verbinden") archiveCommand = null
    generation++
    screenTitle = title
    displayedSection = section
    closeFlyout()
    val container = ActivityContainer(this, scrollContent, conversation)
    frame = container.frame
    surface = container.surface
    page = container.page
    pageBody = container.pageBody
    val header = container.header
    screenHeader = header
    header.bind(
        title,
        conversation,
        ActivityHeaderActions.Companion.forScreen(
            title,
            snapshot != null,
            project != null,
            separateSyncStatus()
        ),
        back,
        object : Actions {
            override fun navigation() {
                openFlyout()
            }

            override fun createChat() {
                createDirect()
            }

            override fun createIntent() {
                compose()
            }

            override fun refresh() {
                this@screen.refresh()
            }
        }, dialog)
    headerBack = header.back
    if (back != null && Build.VERSION.SDK_INT >= 28) surface!!.setAccessibilityPaneTitle(title)
    updateHeaderProject(if ("Anmeldung" == title) null else project)
    screenHeading = header.heading
    loading = null
    return header
}

internal fun MainActivity.updateHeaderProject(project: JSONObject?) {
    screenHeader.identity(
        projectLogo(project), IntentFlow.field(project, "name"),
        IntentFlow.field(project, "key"), if (project == null) null else projectLabel(project)
    )
}

internal fun MainActivity.dp(n: Int): Int {
    return FactoryStyle.dp(this, n)
}

internal fun MainActivity.divider(container: LinearLayout) {
    val line = View(this)
    line.setBackgroundColor(FactoryStyle.LINE)
    container.addView(line, LinearLayout.LayoutParams(-1, dp(1)))
}

internal fun MainActivity.icon(resource: Int, color: Int): ImageView {
    val icon = ImageView(this)
    icon.setImageResource(resource)
    icon.setColorFilter(color)
    return icon
}

internal fun MainActivity.iconButton(
    target: LinearLayout,
    resource: Int,
    label: String,
    action: Runnable?
): NavigationActionView {
    val button = iconButton(resource, label, action)
    addAction(target, button, resource == R.drawable.ic_dots_three)
    return button
}

internal fun MainActivity.iconButton(resource: Int, label: String, action: Runnable?): NavigationActionView {
    return ActivityHeader.Companion.actionButton(this, resource, label, action)
}
