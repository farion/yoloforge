package dev.yoloforge.mobile

import android.content.Context

/** Classify the saved request once for both the success and rejection paths. */
internal class DeliveryRoute(private val method: String, private val path: String) {
    val create = path == "/v1/projects"
    val releaseMutation = releaseMutationPath(path)
    val directArchive = method == "POST" && path.matches(Regex("/v1/directs/[^/]+/archive"))
    val deletedIntent = intentDeletionTarget(method, path)
    val mergerPrompt = ProjectAutomation.mergerPrompt(path)
    val mergerRetry = ProjectAutomation.mergerRetry(path)
    val agentCleanup =
        path.startsWith("/v1/projects/") &&
            path.contains("/agents/") &&
            (path.endsWith("/cleanup") || path.endsWith("/engineer/reset"))
    val projectMutation =
        create ||
            path.startsWith("/v1/projects/") &&
                !releaseMutation &&
                !mergerPrompt &&
                !mergerRetry &&
                !agentCleanup &&
                !ProjectSync.targetRemoval(method, path)

    fun rejection(context: Context, message: String?): String? =
        when {
            mergerPrompt ->
                "Die Factory hat den Integrator-Prompt abgelehnt ($message). Der Entwurf bleibt erhalten."
            mergerRetry -> "Die Factory hat die Integrator-Wiederholung abgelehnt ($message)."
            agentCleanup -> {
                val prefix =
                    if (path.endsWith("/engineer/reset"))
                        context.getString(R.string.engineer_reset_failed)
                    else "Alte Sessions konnten nicht zum Löschen eingereiht werden: "
                prefix + message
            }
            projectMutation ->
                "Öffne die Projekteinstellungen und prüfe den aktuellen Projektstatus."
            path == "/v1/directs" -> "Chat konnte nicht angelegt werden: $message"
            releaseMutation -> message
            path.endsWith("/session-options") ->
                "Session-Einstellungen wurden nicht gespeichert: $message"
            directArchive -> "Chat-Archiv konnte nicht geändert werden: $message"
            deletedIntent != null -> "Intent konnte nicht gelöscht werden: $message"
            method == "DELETE" && path.startsWith("/v1/directs/") ->
                "Chat konnte nicht gelöscht werden: $message"
            sessionPromptPath(path) ->
                "Prompt nicht gesendet: $message. Der Entwurf bleibt erhalten."
            path.startsWith("/v1/questions/") ->
                "Öffne die Frage erneut und prüfe, ob sie noch offen ist."
            else ->
                "Öffne den betroffenen Intent oder die Session erneut und prüfe den aktuellen Status. Entwürfe bleiben erhalten."
        }
}

private val intentDeletionPath = Regex("/v1/tasks/([^/]+)(?:/intent|/inactive)?")

internal fun intentDeletionTarget(method: String, path: String): String? =
    if (method == "DELETE") intentDeletionPath.matchEntire(path)?.groupValues?.get(1) else null
