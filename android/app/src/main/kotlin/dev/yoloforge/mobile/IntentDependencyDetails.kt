package dev.yoloforge.mobile

import org.json.JSONObject

internal fun MainActivity.intentDependencyMenu(
    menu: OverflowMenu,
    flow: IntentFlow,
    ticket: JSONObject,
) {
    menu.action("Abhängigkeiten") { IntentDependencyDetails(this, flow, ticket).show() }
}

private class IntentDependencyDetails(owner: MainActivity, flow: IntentFlow, ticket: JSONObject) :
    OptionPickerDialog(owner) {
    init {
        val settings =
            owner.liveConversation
                ?.takeIf { it.ticket?.optString("id") == ticket.optString("id") }
                ?.intentSettings
                ?.takeIf { it.optLong("revision") == ticket.optLong("revision") }
        val dependencies =
            settings?.optJSONArray("dependencies")?.let { IntentFlow.records(it) }
                ?: (0 until (ticket.optJSONArray("depends_on")?.length() ?: 0)).map { index ->
                    val id = ticket.getJSONArray("depends_on").getString(index)
                    owner.find("tickets", id) ?: JSONObject().put("id", id).put("key", id)
                }
        val rows =
            dependencies.map { row ->
                DependencyOption(
                    row.getString("id"),
                    listOf(
                            row.optString("key"),
                            row.optString("title"),
                            row.optString("status")
                                .takeIf { it.isNotEmpty() }
                                ?.let { IntentFlow.state(row).label(true) }
                                .orEmpty(),
                        )
                        .filter { it.isNotEmpty() }
                        .joinToString(" · "),
                )
            }
        content {
            DependencyDetailsScreen(
                rows,
                owner.online && flow.editable(ticket),
                open = { id ->
                    dismiss()
                    owner.openIntentCard(
                        owner.find("tickets", id) ?: dependencies.first { it.optString("id") == id }
                    )
                },
                edit = {
                    dismiss()
                    owner.beginDraftEdit(ticket)
                },
                close = ::dismiss,
            )
        }
    }
}
