package dev.yoloforge.mobile

import android.view.Gravity
import android.widget.LinearLayout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.style.TextAlign
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.PromptDeliveryNotices.changed
import java.util.Arrays
import org.json.JSONObject

internal fun MainActivity.showSection() {
    when (section) {
        Section.INTENTS -> project()
        Section.SESSIONS -> sessionList()
        Section.ACTIVITY -> projectAgents()
        Section.RELEASES -> releases()
        Section.SYNC -> projectSync()
        Section.INFRASTRUCTURE -> infrastructure()
        Section.LOG -> showLog()
        Section.OVERVIEW -> overview()
    }
}

internal fun MainActivity.showEmptyProjectPage(): Boolean {
    if (snapshot == null || array("projects").length() != 0) return false
    screen("Factory", false)
    pageBody!!.setBackground(sectionBackground.drawable(getAssets(), Section.OVERVIEW.artwork))
    page!!.setGravity(Gravity.CENTER)
    collectionContent(labels = listOf("Noch kein Projekt angelegt")) {
        androidx.compose.material3.Text("Noch kein Projekt angelegt",
            modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center,
            color = androidx.compose.ui.graphics.Color(FactoryStyle.MUTED),
            fontSize = 24.sp)
    }
    return true
}

internal fun MainActivity.separateSyncStatus(): Boolean {
    return intentFlow().supports(ProjectSync.STATUS_CAPABILITY)
}

internal fun MainActivity.selectProject(project: String?) {
    if (projectId != project) {
        chatListShell = null
        intentListShell = null
        overviewScrolls = null
        overviewMotion = null
        Arrays.fill(overviewScrollY, 0)
        Arrays.fill(overviewExpanded, false)
        overviewStage = 0
    }
    projectId = project
    syncStatus.select(projectId, IntentFlow.field(snapshot, "boot_id"))
}

internal fun MainActivity.setSnapshot(fresh: JSONObject?) {
    for (error in changed(snapshot, fresh)) toast(error)
    if (fresh == null) loadedView = null
    else requireNotNull(loadedView).response.put("snapshot", fresh)
    syncStatus.select(projectId, IntentFlow.field(snapshot, "boot_id"))
}

internal fun MainActivity.setView(fresh: ApiView) {
    for (error in changed(snapshot, fresh.snapshot)) toast(error)
    loadedView = fresh
    syncStatus.select(projectId, IntentFlow.field(snapshot, "boot_id"))
}

internal fun MainActivity.intentFlow(): IntentFlow = loadedView?.flow() ?: IntentFlow(null)
