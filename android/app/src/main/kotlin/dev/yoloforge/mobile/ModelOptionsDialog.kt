package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

internal class ModelOptionsDialog(
    context: Context,
    title: String,
    private val options: DirectOptions,
    private val models: List<DirectOptions.Model>,
    selected: Int,
    reasoning: JSONObject,
    description: String?,
    private val accept: (Int, JSONObject) -> Unit,
) : OptionPickerDialog(context) {
    private var selected by mutableIntStateOf(selected.coerceIn(models.indices))
    private var reasoning by mutableStateOf(ReasoningOptions.normalize(reasoning,
        options.variants(models[this.selected].value() ?: options.effectiveModel)))

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            val model = models[this.selected].value() ?: options.effectiveModel
            val variants = options.variants(model)
            val choices = ReasoningOptions.choices(variants)
            val index = choices.indexOfFirst { it.toString() == this.reasoning.toString() }.coerceAtLeast(0)
            PickerFrame(title, description, metrics.heightPixels * .8f / metrics.density, {
                Column(Modifier.padding(top = 12.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Modell")
                    StartPicker("Modell", models.map { it.label() }, this@ModelOptionsDialog.selected, { next ->
                        this@ModelOptionsDialog.selected = next
                        this@ModelOptionsDialog.reasoning = ReasoningOptions.normalize(this@ModelOptionsDialog.reasoning,
                            options.variants(models[next].value() ?: options.effectiveModel))
                    })
                    Text("Reasoning")
                    StartPicker("Reasoning", choices.map { ReasoningOptions.label(it,
                        context.getString(R.string.reasoning_inherit), context.getString(R.string.reasoning_model_default)) }, index,
                        { next -> this@ModelOptionsDialog.reasoning = choices[next] }, variants.isNotEmpty())
                }
            }, {
                PickerButtons(::cancel, {
                    if (completion.claim()) {
                        accept(this.selected, this.reasoning)
                        dismiss()
                    }
                })
            })
        }
    }
}
