package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun McpPickerScreen(
    title: String,
    description: String?,
    state: McpPickerUiState,
    maxHeight: Float,
    toggle: (String, Boolean) -> Unit,
    cancel: () -> Unit,
    save: () -> Unit,
    requiredName: @Composable (String) -> String,
) {
    PickerFrame(
        title,
        description,
        maxHeight,
        {
            if (state.choices.isEmpty() && state.catalogKnown)
                Text(
                    "Für dieses Projekt sind keine MCPs freigegeben.",
                    Modifier.padding(vertical = 12.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 14.sp,
                )
            else if (state.choices.isNotEmpty())
                LazyColumn(Modifier.weight(1f, fill = false).fillMaxWidth().padding(top = 12.dp)) {
                    items(state.choices, key = { it.id }) { choice ->
                        val checked = state.checked(choice)
                        val reason =
                            if (choice.required) "Diese MCP-Auswahl wird vom Projekt vorgegeben."
                            else null
                        TooltipBox(
                            positionProvider =
                                TooltipDefaults.rememberTooltipPositionProvider(
                                    TooltipAnchorPosition.Above
                                ),
                            tooltip = { PlainTooltip { Text(reason ?: choice.name) } },
                            state = rememberTooltipState(),
                        ) {
                            Row(
                                Modifier.fillMaxWidth()
                                    .heightIn(min = 48.dp)
                                    .semantics { if (reason != null) stateDescription = reason }
                                    .toggleable(
                                        checked,
                                        enabled = !choice.required,
                                        role = Role.Checkbox,
                                        onValueChange = { toggle(choice.id, it) },
                                    ),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Checkbox(
                                    checked,
                                    onCheckedChange = null,
                                    enabled = !choice.required,
                                )
                                Text(
                                    if (choice.required) requiredName(choice.name) else choice.name,
                                    Modifier.padding(start = 12.dp, top = 8.dp, bottom = 8.dp),
                                )
                            }
                        }
                    }
                }
        },
        { PickerButtons(cancel, save) },
    )
}
