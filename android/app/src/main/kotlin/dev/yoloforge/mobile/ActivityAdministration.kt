package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.lifecycle.ViewModelProvider
import kotlinx.serialization.json.JsonObject
import org.json.JSONObject

internal val MainActivity.administration: AdministrationViewModel
    get() = ViewModelProvider(this)[AdministrationViewModel::class.java]

internal fun MainActivity.administrationSettings(project: JSONObject? = null) {
    val model = administration
    val client =
        try {
            api()
        } catch (_: Exception) {
            toast("Bitte zuerst anmelden.")
            return
        }
    model.bind(client)
    model.runners =
        records(snapshot?.optJSONArray("runners")).map {
            it.getString("id") to it.optString("name")
        }
    model.enter(project)
    screen(
        getString(
            if (project == null) R.string.administration_factory
            else R.string.administration_project
        ),
        false,
        { administrationBack() },
        project,
        administrationRoute = true,
    )
    val content = collectionContent {
        CompositionLocalProvider(LocalSettingsSecretInput provides { SecureValueInput(it) }) {
            AdministrationContent(
                model,
                close = {
                    model.active = false
                    showSection()
                },
                values = { document -> AdministrationValues(model, document) },
                language = { AdministrationLanguage(model) },
                skills = { document -> SkillAdministration(model, document, ::pickSkillImport) },
            )
        }
    }
    content.layoutParams = android.widget.LinearLayout.LayoutParams(-1, -1)
}

private fun MainActivity.administrationBack() {
    val model = administration
    model.back {
        model.active = false
        showSection()
    }
}

@Composable
private fun AdministrationContent(
    model: AdministrationViewModel,
    close: () -> Unit,
    values: @Composable (SettingsDocument) -> Unit,
    language: @Composable () -> Unit,
    skills: @Composable (SettingsDocument) -> Unit,
) {
    if (model.leaving) {
        SettingsConfirmation(
            "Einstellungen verlassen?",
            "Ungespeicherte Eingaben bleiben auf diesem Gerät im Arbeitsspeicher erhalten. Beim Trennen der Factory werden sie entfernt.",
            { model.leaving = false },
            model::confirmNavigation,
        )
    }
    if (model.discard) {
        SettingsConfirmation(
            "Ungespeicherte Änderungen",
            "Änderungen verwerfen? Bei Abbrechen bleiben alle Eingaben erhalten.",
            { model.discard = false },
            model::discardAndBack,
        )
    }
    val selected = model.section
    if (selected == null) {
        AdministrationOverview(
            model.project?.optString("name"),
            { null },
            { painterResource(administrationIcon(it)) },
        ) {
            model.open(it)
        }
        return
    }
    Column(Modifier.fillMaxSize()) {
        Row {
            TextButton({ model.back(close) }) {
                Text("${settingsLabel("Zurück")} · ${settingsLabel(selected.title)}")
            }
            if (selected != AdministrationSection.Language) {
                TextButton({ model.load(force = true) }, enabled = model.current?.busy != true) {
                    SettingsText("Erneut laden")
                }
            }
        }
        if (selected == AdministrationSection.Language) {
            language()
            return@Column
        }
        val document = model.current
        if (document == null || document.draft == null) {
            if (document?.busy == true) CircularProgressIndicator()
            document?.error?.let { Text(it) }
            TextButton({ model.load() }) { SettingsText("Erneut laden") }
            return@Column
        }
        if (document.incoming != null) {
            SettingsText(
                "Die Einstellungen wurden auf der Factory geändert. Deine Eingaben bleiben erhalten."
            )
            TextButton(document::reapply) {
                SettingsText("Eigene Änderungen auf den neuen Stand anwenden")
            }
            TextButton(document::discard) { SettingsText("Factory-Stand übernehmen") }
        }
        Box(Modifier.weight(1f)) {
            when (selected) {
                AdministrationSection.Models ->
                    model.factory?.let {
                        ModelAdministrationScreen(document, it, model.project != null)
                    }
                AdministrationSection.Limits -> {
                    if (model.tokenBudget) TokenBudgetSettings(document)
                    else {
                        Column(Modifier.fillMaxSize()) {
                            TextButton({
                                model.navigate {
                                    model.tokenBudget = true
                                    model.load()
                                }
                            }) {
                                SettingsText("Token-Budget")
                            }
                            Box(Modifier.weight(1f)) { SessionLimitSettings(document) }
                        }
                    }
                }
                AdministrationSection.Supervisor ->
                    if (document.draft == JsonObject(emptyMap()))
                        SettingsText(
                            "Der Supervisor ist für dieses Projekt noch nicht eingerichtet."
                        )
                    else SupervisorSettings(document)
                AdministrationSection.Mcps ->
                    if (model.project != null) ProjectMcpSettings(document, model.choices)
                    else McpAdministration(model, document)
                AdministrationSection.Skills -> skills(document)
                AdministrationSection.Providers -> ProviderAdministration(model, document)
                AdministrationSection.Values -> values(document)
                AdministrationSection.Devices -> DeviceAdministration(model, document, close)
                AdministrationSection.General -> ProjectDocumentEditor(document)
                AdministrationSection.Language -> Unit
            }
        }
        if (
            selected in
                listOf(
                    AdministrationSection.General,
                    AdministrationSection.Models,
                    AdministrationSection.Limits,
                    AdministrationSection.Supervisor,
                ) ||
                selected in listOf(AdministrationSection.Skills, AdministrationSection.Mcps) &&
                    model.project != null
        ) {
            SettingsSaveFooter(
                document.changed && document.incoming == null,
                document.busy,
                document.error,
                model::save,
            )
            if (document.confirmed && !document.changed) SettingsText("Gespeichert.")
        }
    }
}

private fun administrationIcon(section: AdministrationSection) =
    when (section) {
        AdministrationSection.General -> R.drawable.ic_gear
        AdministrationSection.Models,
        AdministrationSection.Providers -> R.drawable.ic_robot
        AdministrationSection.Skills -> R.drawable.ic_folder_simple
        AdministrationSection.Mcps -> R.drawable.ic_hard_drives
        AdministrationSection.Values -> R.drawable.ic_shield_check
        AdministrationSection.Limits -> R.drawable.ic_chart_line
        AdministrationSection.Supervisor -> R.drawable.ic_pulse
        AdministrationSection.Devices -> R.drawable.ic_device_mobile
        AdministrationSection.Language -> R.drawable.ic_globe
    }
