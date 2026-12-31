package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
    private var reasoning by
        mutableStateOf(
            ReasoningOptions.normalize(
                reasoning,
                options.variants(models[this.selected].value ?: options.effectiveModel),
            )
        )

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            val model = models[this.selected].value ?: options.effectiveModel
            val variants = options.variants(model)
            val choices = ReasoningOptions.choices(variants)
            val index =
                choices.indexOfFirst { it.toString() == this.reasoning.toString() }.coerceAtLeast(0)
            ModelOptionsScreen(
                title,
                description,
                metrics.heightPixels * .8f / metrics.density,
                startPickerStyle(),
                models = models.map { it.label },
                model = this.selected,
                reasonings =
                    choices.map {
                        ReasoningOptions.label(
                            it,
                            context.getString(R.string.reasoning_inherit),
                            context.getString(R.string.reasoning_model_default),
                        )
                    },
                reasoning = index,
                reasoningEnabled = variants.isNotEmpty(),
                selectModel = { next ->
                    this.selected = next
                    this.reasoning =
                        ReasoningOptions.normalize(
                            this.reasoning,
                            options.variants(models[next].value ?: options.effectiveModel),
                        )
                },
                selectReasoning = { next -> this.reasoning = choices[next] },
                cancel = ::cancel,
                save = {
                    if (completion.claim()) {
                        accept(this.selected, this.reasoning)
                        dismiss()
                    }
                },
            )
        }
    }
}
