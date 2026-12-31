package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue

internal class ChoicePickerDialog(
    context: Context,
    title: String,
    labels: List<String>,
    selected: Int,
    private val immediate: Boolean,
    description: String?,
    private val accept: (Int) -> Unit,
    private val cancelLabel: String = "Abbrechen",
) : OptionPickerDialog(context) {
    private val model = ChoicePickerModel(labels, selected)
    private var selection by mutableIntStateOf(model.selected)

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            ChoicePickerScreen(
                title,
                description,
                model.labels,
                selection,
                immediate,
                metrics.heightPixels * .8f / metrics.density,
                ::select,
                ::cancel,
                ::save,
                cancelLabel,
            )
        }
    }

    private fun select(index: Int) {
        model.select(index)
        selection = model.selected
        if (immediate) save()
    }

    private fun save() {
        if (!model.valid() || !completion.claim()) return
        accept(model.selected)
        dismiss()
    }
}
