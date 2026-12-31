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
import org.json.JSONObject

internal fun MainActivity.projectChooser(current: JSONObject?, navigation: ScrollView): View {
    val projects = records(array("projects"))
    fun options(): List<ProjectChoice> {
        val flow = intentFlow()
        return projects.map { project ->
            ProjectChoice(
                project.optString("id"),
                project.optString("name"),
                attention = if (online) flow.overviewAttention(project.optString("id")) else null,
                loadLogo = { projectLogo(project) },
            )
        }
    }
    return androidx.compose.ui.platform.ComposeView(this).apply {
        setViewCompositionStrategy(
            androidx.compose.ui.platform.ViewCompositionStrategy
                .DisposeOnDetachedFromWindowOrReleasedFromPool
        )
        setContent {
            var choices by remember { mutableStateOf(options()) }
            YoloTheme {
                ProjectChooserScreen(
                    choices,
                    current?.optString("id"),
                    beforeOpen = {
                        if (flyoutClosing || !isAttachedToWindow) false
                        else {
                            navigation.animate().cancel()
                            navigation.translationX = 0f
                            choices = options()
                            true
                        }
                    },
                    select = { id ->
                        if (isAttachedToWindow && !flyoutClosing)
                            projects
                                .firstOrNull { it.optString("id") == id }
                                ?.let { chooseProject(it) }
                    },
                )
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
    } else if (
        Arrays.asList<Section?>(
                Section.INTENTS,
                Section.SESSIONS,
                Section.ACTIVITY,
                Section.RELEASES,
            )
            .contains(section)
    ) {
        val current = section
        closeFlyout()
        showSection()
        frame.post { if (section == current) openFlyout() }
    } else {
        // Global pages stay visible; update their project identity and the flyout.
        updateHeaderProject(project)
        closeFlyout()
        openFlyout()
    }
}

internal fun MainActivity.projectPage(before: String?) {
    screen("Projekte", { this.showSection() }, null)
    contentLoading("Die Projekte werden gerade geladen.")
    val started = generation
    navigationRead {
        try {
            val result =
                api()
                    .request(
                        "GET",
                        "/v1/projects" + (if (before == null) "" else "?before=" + before),
                        null,
                    )
            ui {
                if (generation != started) return@ui
                loading(false)
                for (row in records(result.optJSONArray("entries"))) {
                    navigationRow(
                        page,
                        R.drawable.ic_list_checks,
                        row.optString("label"),
                        false,
                        0,
                    ) {
                        selectProject(row.optString("id"))
                        try {
                            vault.put(
                                "project-choice:" + api().base,
                                JSONObject().put("id", projectId),
                            )
                        } catch (failure: Exception) {
                            toast("Projektauswahl konnte nicht gespeichert werden.")
                        }
                        project()
                    }
                }
                if (before != null) collectionAction(page, "Erste Seite") { projectPage(null) }
                val next = result.optString("next", "")
                if (!result.isNull("next") && !next.isEmpty())
                    collectionAction(page, "Nächste Seite") { projectPage(next) }
            }
        } catch (failure: Exception) {
            ui {
                if (generation == started) {
                    loading(false)
                    toast("Projekte konnten nicht geladen werden.")
                    collectionAction(page, "Erneut versuchen") { projectPage(before) }
                }
            }
        }
    }
}

internal fun MainActivity.projectUsage(project: JSONObject?) {
    if (project == null) return
    closeFlyout()
    screen("Verbrauch - " + project.optString("name"), { this.returnToProjectMenu() }, project)
    val started = generation
    val status =
        collectionContent(labels = listOf("Verbrauch wird geladen …")) {
            IntentLiteralScreen("Verbrauch wird geladen …", FactoryStyle.MUTED)
        }
    contentLoading("Der Verbrauch wird gerade geladen.")
    navigationRead {
        val result =
            read(
                ProjectUsage.Reader { path -> api().request("GET", path, null) },
                project.optString("id"),
                project.optLong("created_unix_ms"),
                LocalDate.now(),
            )
        ui {
            if (generation != started) return@ui
            loading(false)
            val text =
                (if (result.error == null) result.summary!!.text() else result.error).orEmpty()
            status.show(listOf(text)) {
                IntentLiteralScreen(
                    text,
                    if (result.error == null) FactoryStyle.TEXT else FactoryStyle.RED,
                )
            }
            button("Neu laden") { projectUsage(project) }
        }
    }
}

internal fun MainActivity.loadProjectDetail(project: JSONObject, render: (JSONObject) -> Unit) {
    screen("Projekteinstellungen", { this.returnToProjectMenu() }, project)
    contentLoading("Das Projekt wird gerade geladen.")
    val started = generation
    navigationRead {
        try {
            val detail = api().request("GET", projectPath(project), null)
            ui { if (generation == started) render(detail) }
        } catch (failure: Exception) {
            ui {
                if (generation == started) {
                    loading(false)
                    toast("Projekt konnte nicht geladen werden.")
                    button("Erneut versuchen") { loadProjectDetail(project, render) }
                }
            }
        }
    }
}

internal fun MainActivity.returnToProjectMenu() {
    showSection()
    frame.post { this.openFlyout() }
}
