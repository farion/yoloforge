package dev.yoloforge.mobile

import android.view.View
import android.widget.ScrollView
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import dev.yoloforge.mobile.ProjectUsage.read
import java.time.LocalDate
import java.util.Arrays
import java.util.function.Consumer
import org.json.JSONObject

internal fun MainActivity.projectChooser(current: JSONObject?, navigation: ScrollView): View {
    val projects = records(array("projects"))
    fun options(): List<ProjectChoice> {
        val flow = IntentFlow(snapshot)
        return projects.map { project ->
            ProjectChoice(project.optString("id"), project.optString("name"),
                attention = if (online) flow.overviewAttention(project.optString("id")) else null,
                loadLogo = { projectLogo(project) })
        }
    }
    return androidx.compose.ui.platform.ComposeView(this).apply {
        setViewCompositionStrategy(androidx.compose.ui.platform.ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
        setContent {
            var choices by remember { mutableStateOf(options()) }
            YoloTheme {
                ProjectChooserScreen(choices, current?.optString("id"), beforeOpen = {
                    if (flyoutClosing || !isAttachedToWindow) false else {
                        navigation.animate().cancel()
                        navigation.translationX = 0f
                        choices = options()
                        true
                    }
                }, select = { id ->
                    if (isAttachedToWindow && !flyoutClosing)
                        projects.firstOrNull { it.optString("id") == id }?.let { chooseProject(it) }
                })
            }
        }
    }
}

internal fun MainActivity.chooseProject(project: JSONObject) {
    val id = project.optString("id")
    if (id == projectId) return
    selectProject(id)
    try {
        vault.put("project-choice:" + api().base, JSONObject().put("id", id))
    } catch (ignored: Exception) {
        toast("Projektauswahl konnte nicht gespeichert werden.")
    }
    if (section == Section.OVERVIEW) {
        closeFlyout()
        overview(true)
    } else if (Arrays.asList<Section?>(
            Section.INTENTS,
            Section.SESSIONS,
            Section.ACTIVITY,
            Section.RELEASES
        ).contains(section)
    ) {
        val current = section
        closeFlyout()
        showSection()
        frame!!.post(Runnable { if (section == current) openFlyout() })
    } else {
        // Global pages stay visible; update their project identity and the flyout.
        updateHeaderProject(project)
        closeFlyout()
        openFlyout()
    }
}

internal fun MainActivity.projectPage(before: String?) {
    screen("Projekte", Runnable { this.showSection() }, null)
    contentLoading("Die Projekte werden gerade geladen.")
    val started = generation
    navigationRead(MainActivity.Work {
        try {
            val result = api().request(
                "GET",
                "/v1/projects" + (if (before == null) "" else "?before=" + before),
                null
            )
            ui(Runnable ui@{
                if (generation != started) return@ui
                loading(false)
                for (row in records(result.optJSONArray("entries"))) {
                    navigationRow(
                        page!!,
                        R.drawable.ic_list_checks,
                        row.optString("label"),
                        false,
                        0,
                        Runnable {
                            selectProject(row.optString("id"))
                            try {
                                vault.put(
                                    "project-choice:" + api().base,
                                    JSONObject().put("id", projectId)
                                )
                            } catch (failure: Exception) {
                                toast("Projektauswahl konnte nicht gespeichert werden.")
                            }
                            project()
                        })
                }
                if (before != null) collectionAction(page, "Erste Seite", Runnable { projectPage(null) })
                val next = result.optString("next", "")
                if (!result.isNull("next") && !next.isEmpty()) collectionAction(page,
                    "Nächste Seite",
                    Runnable { projectPage(next) })
            })
        } catch (failure: Exception) {
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    toast("Projekte konnten nicht geladen werden.")
                    collectionAction(page, "Erneut versuchen", Runnable { projectPage(before) })
                }
            })
        }
    })
}

internal fun MainActivity.projectUsage(project: JSONObject?) {
    if (project == null) return
    closeFlyout()
    screen(
        "Verbrauch - " + project.optString("name"),
        Runnable { this.returnToProjectMenu() },
        project
    )
    val started = generation
    val status = collectionContent(labels = listOf("Verbrauch wird geladen …")) {
        IntentLiteralScreen("Verbrauch wird geladen …", FactoryStyle.MUTED)
    }
    contentLoading("Der Verbrauch wird gerade geladen.")
    navigationRead(MainActivity.Work {
        val result = read(
            ProjectUsage.Reader { path -> api().request("GET", path, null) },
            project.optString("id"), project.optLong("created_unix_ms"), LocalDate.now()
        )
        ui(Runnable ui@{
            if (generation != started) return@ui
            loading(false)
            val text = (if (result.error() == null) result.summary()!!.text() else result.error()).orEmpty()
            status.show(listOf(text)) { IntentLiteralScreen(text, if (result.error() == null) FactoryStyle.TEXT else FactoryStyle.RED) }
            button("Neu laden", Runnable { projectUsage(project) })
        })
    })
}

internal fun MainActivity.loadProjectDetail(project: JSONObject, render: Consumer<JSONObject>) {
    screen("Projekteinstellungen", Runnable { this.returnToProjectMenu() }, project)
    contentLoading("Das Projekt wird gerade geladen.")
    val started = generation
    navigationRead(MainActivity.Work {
        try {
            val detail = api().request("GET", projectPath(project), null)
            ui(Runnable ui@{ if (generation == started) render.accept(detail) })
        } catch (failure: Exception) {
            ui(Runnable ui@{
                if (generation == started) {
                    loading(false)
                    toast("Projekt konnte nicht geladen werden.")
                    button("Erneut versuchen", Runnable { loadProjectDetail(project, render) })
                }
            })
        }
    })
}

internal fun MainActivity.returnToProjectMenu() {
    showSection()
    frame!!.post(Runnable { this.openFlyout() })
}
