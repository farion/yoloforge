package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Reuses the existing project form and validation, with the shared revision-aware draft lifecycle.
 */
@Composable
fun ProjectDocumentEditor(document: SettingsDocument) {
    val draft = document.draft ?: return
    val state =
        remember(document, document.resetVersion) {
            ProjectEditorState(
                ProjectConfigurationSnapshot(
                    ProjectEditorValues(
                        ProjectIdentityValues(draft.string("name"), draft.string("key")),
                        draft.string("repository"),
                        draft.string("base_branch"),
                        draft.settingsBoolean("cross_project_logs"),
                    ),
                    draft.string("revision").toLongOrNull(),
                )
            )
        }
    LaunchedEffect(state) {
        snapshotFlow { state.values }
            .collect { values ->
                val current = document.draft ?: return@collect
                document.replace(
                    JsonObject(
                        current +
                            mapOf(
                                "name" to JsonPrimitive(values.identity.name),
                                "key" to JsonPrimitive(values.identity.key),
                                "repository" to JsonPrimitive(values.repository),
                                "base_branch" to JsonPrimitive(values.branch),
                                "cross_project_logs" to JsonPrimitive(values.crossProjectLogs),
                            )
                    )
                )
            }
    }
    SettingsColumn { ProjectEditorScreen(state) {} }
}
