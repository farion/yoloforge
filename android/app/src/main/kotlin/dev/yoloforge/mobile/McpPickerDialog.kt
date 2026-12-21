package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.function.Consumer

internal class McpPickerDialog(
    context: Context,
    title: String,
    choices: List<DirectOptions.Mcp>,
    selected: Collection<String>,
    description: String?,
    private val accept: Consumer<Set<String>>,
) : OptionPickerDialog(context) {
    private val model = McpPickerModel(choices, selected)
    private var state by mutableStateOf(model.snapshot())

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            McpPickerScreen(title, description, state, metrics.heightPixels * .8f / metrics.density,
                { id, checked -> model.toggle(id, checked); state = model.snapshot() }, ::dismiss, ::save)
        }
    }

    fun replaceChoices(choices: List<DirectOptions.Mcp>, selectNewDefaults: Boolean) {
        model.refresh(choices, selectNewDefaults)
        state = model.snapshot()
    }

    private fun save() {
        if (!completion.claim()) return
        accept.accept(model.selection())
        dismiss()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun McpPickerScreen(
    title: String,
    description: String?,
    state: McpPickerUiState,
    maxHeight: Float,
    toggle: (String, Boolean) -> Unit,
    cancel: () -> Unit,
    save: () -> Unit,
) {
    PickerFrame(title, description, maxHeight, {
        if (state.choices.isEmpty() && state.catalogKnown) Text("Für dieses Projekt sind keine MCPs freigegeben.", Modifier.padding(vertical = 12.dp),
            color = Color(FactoryStyle.MUTED), fontSize = 14.sp)
        else if (state.choices.isNotEmpty()) LazyColumn(Modifier.weight(1f, fill = false).fillMaxWidth().padding(top = 12.dp)) {
            items(state.choices, key = { it.id() }) { choice ->
                val checked = choice.required() || choice.id() in state.selected
                val reason = if (choice.required()) "Diese MCP-Auswahl wird vom Projekt vorgegeben." else null
                TooltipBox(
                    positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
                    tooltip = { PlainTooltip { Text(reason ?: choice.name()) } },
                    state = rememberTooltipState(),
                ) {
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp)
                            .semantics { if (reason != null) stateDescription = reason }
                            .toggleable(checked, enabled = !choice.required(), role = Role.Checkbox,
                                onValueChange = { toggle(choice.id(), it) }),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(checked, onCheckedChange = null, enabled = !choice.required())
                        Text(
                            if (choice.required()) stringResource(R.string.mcp_required_name, choice.name()) else choice.name(),
                            Modifier.padding(start = 12.dp, top = 8.dp, bottom = 8.dp),
                        )
                    }
                }
            }
        }
    }, { PickerButtons(cancel, save) })
}
