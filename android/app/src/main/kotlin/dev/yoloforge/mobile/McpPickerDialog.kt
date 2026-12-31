package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource

internal class McpPickerDialog(
    context: Context,
    title: String,
    choices: List<McpChoice>,
    selected: Collection<String>,
    description: String?,
    private val accept: (Set<String>) -> Unit,
) : OptionPickerDialog(context) {
    private val model = McpPickerModel(choices, selected)
    private var state by mutableStateOf(model.snapshot())

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            McpPickerScreen(
                title,
                description,
                state,
                metrics.heightPixels * .8f / metrics.density,
                { id, checked ->
                    model.toggle(id, checked)
                    state = model.snapshot()
                },
                ::dismiss,
                ::save,
                requiredName = { stringResource(R.string.mcp_required_name, it) },
            )
        }
    }

    fun replaceChoices(choices: List<McpChoice>, selectNewDefaults: Boolean) {
        model.refresh(choices, selectNewDefaults)
        state = model.snapshot()
    }

    private fun save() {
        if (!completion.claim()) return
        accept(model.selection())
        dismiss()
    }
}
