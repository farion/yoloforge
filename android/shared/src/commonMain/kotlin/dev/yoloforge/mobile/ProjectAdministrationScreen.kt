package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.text.input.KeyboardType
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull

@Composable
fun SessionLimitSettings(document: SettingsDocument) {
    val draft = document.draft ?: return
    SettingsColumn {
        SettingsHeading("SESSIONS")
        val sessions = draft.string("max_sessions").toIntOrNull() ?: 1
        SettingsChoice("Gleichzeitige Sessions", sessions, (1..16).toList(), Int::toString) {
            document.edit("max_sessions", JsonPrimitive(it))
        }
        SettingsText("1 bis 16 gleichzeitige Sessions pro Projekt.")
    }
}

@Composable
fun TokenBudgetSettings(document: SettingsDocument) {
    val draft = document.draft ?: return
    SettingsColumn {
        SettingsHeading("TOKEN-BUDGET")
        listOf("work" to "Arbeit", "orchestration" to "Orchestrierung", "memory" to "Projektwissen")
            .forEach { (key, title) ->
                val limits = draft.objectAt("limits")
                val unlimited = limits[key] == null || limits[key] == JsonNull
                SettingsToggle(title, "Unbegrenzt", unlimited) {
                    document.edit(
                        "limits",
                        JsonObject(limits + (key to if (it) JsonNull else JsonPrimitive(0))),
                    )
                }
                if (!unlimited) {
                    SettingsInput(
                        "$title: Tokens",
                        limits.string(key),
                        {
                            document.edit("limits", JsonObject(limits + (key to JsonPrimitive(it))))
                        },
                        keyboard = KeyboardType.Number,
                        help = "Ganze Zahl ab 0; 0 erlaubt keine weiteren Tokens.",
                    )
                }
            }
    }
}

@Composable
fun SupervisorSettings(document: SettingsDocument) {
    val draft = document.draft ?: return
    val enabled = (draft["enabled"] as? JsonPrimitive)?.booleanOrNull == true
    SettingsColumn {
        SettingsToggle("Supervisor", "Projektüberwachung aktivieren", enabled) {
            document.edit("enabled", JsonPrimitive(it))
        }
        if (enabled) {
            SettingsInput(
                "Auswertungsbudget",
                draft.string("evaluation_budget"),
                { document.edit("evaluation_budget", JsonPrimitive(it)) },
                keyboard = KeyboardType.Number,
                help = "0 bis 100 Auswertungen",
            )
            SettingsInput(
                "Intervall in Sekunden",
                draft.string("interval_seconds"),
                { document.edit("interval_seconds", JsonPrimitive(it)) },
                keyboard = KeyboardType.Number,
                help = "30 bis 86400 Sekunden",
            )
        }
    }
}

@Composable
fun ProjectMcpSettings(document: SettingsDocument, choices: JsonArray) {
    val draft = document.draft ?: return
    val required = (draft["required"] as? JsonArray).orEmpty()
    val optional = (draft["optional"] as? JsonArray).orEmpty()
    val granted = (required + optional).distinct()
    SettingsColumn {
        SettingsHeading("FACTORY-MCPS FREIGEBEN")
        SettingsText(
            "MCPs sind optionale Zusatzwerkzeuge. Nicht erreichbare Server blockieren keine Aufträge."
        )
        val known = choices.mapNotNull { it as? JsonObject }
        val rows =
            known +
                granted
                    .filter { id -> known.none { it["id"] == id } }
                    .map { JsonObject(mapOf("id" to it, "name" to it)) }
        rows.forEach { choice ->
            val id = choice["id"] ?: return@forEach
            SettingsCheck(choice.string("name"), id in granted) { checked ->
                if (!checked || granted.size < 8) {
                    // Historical required entries retain their wire representation until edited.
                    document.edit("required", JsonArray(required.filter { it != id }))
                    document.edit(
                        "optional",
                        JsonArray(
                            if (checked) (optional + id).distinct()
                            else optional.filter { it != id }
                        ),
                    )
                }
            }
        }
        SettingsText("Maximal acht MCPs pro Projekt.")
    }
}
