package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.util.function.IntConsumer

internal data class ChatStartOptionsUiState(
    val runners: List<String>,
    val runner: Int,
    val fixedRunner: Boolean,
    val models: List<String>,
    val model: Int,
    val reasonings: List<String> = listOf("Erben", "Modellstandard"),
    val reasoning: Int = 0,
    val reasoningEnabled: Boolean = false,
)

/** Java boundary has no Spinner or mutable widget-derived selection. */
internal class ChatStartOptionsView private constructor(
    parent: LinearLayout,
    runners: List<String>,
    runner: Int,
    fixedRunner: Boolean,
    models: List<String>,
    model: Int,
    private val modelSelected: IntConsumer,
    private val openMcps: Runnable,
) {
    private var state by mutableStateOf(
        ChatStartOptionsUiState(runners.toList(), runner, fixedRunner, models.toList(), model),
    )
    private var reasoningSelected = IntConsumer {}

    fun reasoning(choices: List<String>, index: Int, enabled: Boolean, select: IntConsumer) {
        reasoningSelected = select
        state = state.copy(reasonings = choices, reasoning = index, reasoningEnabled = enabled)
    }

    init {
        require(runners.isNotEmpty() && runner in runners.indices)
        require(models.isNotEmpty() && model in models.indices)
        val view = ComposeView(parent.context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent { this@ChatStartOptionsView.Content() }
        }
        parent.addView(view, LinearLayout.LayoutParams(-1, -2))
    }

    fun runnerIndex(): Int = state.runner

    fun selectModel(index: Int) {
        require(index in state.models.indices)
        state = state.copy(model = index)
    }

    @Composable
    private fun Content() {
        YoloTheme {
            ChatStartOptionsScreen(
                state,
                selectRunner = { state = state.copy(runner = it) },
                selectModel = {
                    selectModel(it)
                    modelSelected.accept(it)
                },
                openMcps = { openMcps.run() },
                selectReasoning = {
                    state = state.copy(reasoning = it)
                    reasoningSelected.accept(it)
                },
            )
        }
    }

    companion object {
        @JvmStatic
        fun create(
            parent: LinearLayout,
            runners: List<String>,
            runner: Int,
            fixedRunner: Boolean,
            models: List<String>,
            model: Int,
            modelSelected: IntConsumer,
            openMcps: Runnable,
        ): ChatStartOptionsView = ChatStartOptionsView(
            parent, runners, runner, fixedRunner, models, model, modelSelected, openMcps,
        )
    }
}

@Composable
internal fun ChatStartOptionsScreen(
    state: ChatStartOptionsUiState,
    selectRunner: (Int) -> Unit,
    selectModel: (Int) -> Unit,
    openMcps: () -> Unit,
    selectReasoning: (Int) -> Unit = {},
) {
    BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        val stacked = maxWidth < 508.dp
        val controls: @Composable () -> Unit = {
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                if (state.fixedRunner) {
                    Text("Runner: ${state.runners[state.runner]}", Modifier.heightIn(min = 48.dp).padding(12.dp))
                } else StartPicker("Runner", state.runners, state.runner, selectRunner)
            }
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                StartPicker("Modell", state.models, state.model, selectModel)
            }
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                StartPicker("Reasoning", state.reasonings, state.reasoning, selectReasoning, state.reasoningEnabled)
            }
            Box(Modifier.width(if (stacked) 220.dp else 88.dp)) {
                StartControl("MCPs", stringResource(R.string.session_mcps), openMcps)
            }
        }
        if (stacked) Column(
            Modifier.widthIn(max = 220.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
        ) { controls() }
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { controls() }
    }
}

@Composable
private fun StartControl(label: String, value: String, click: () -> Unit, enabled: Boolean = true) {
    Button(
        onClick = click, shape = FactoryControlShape, enabled = enabled,
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        colors = ButtonDefaults.buttonColors(containerColor = Color(FactoryStyle.CONTROL), contentColor = Color(FactoryStyle.TEXT)),
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics { contentDescription = label },
    ) {
        Text(value, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Icon(painterResource(R.drawable.ic_caret_down), contentDescription = null)
    }
}

@Composable
internal fun StartPicker(label: String, choices: List<String>, index: Int, select: (Int) -> Unit, enabled: Boolean = true) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        StartControl(label, choices[index], { expanded = true }, enabled)
        DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
            for ((position, title) in choices.withIndex()) {
                DropdownMenuItem(
                    text = { Text(title) },
                    onClick = {
                        expanded = false
                        select(position)
                    },
                )
            }
        }
    }
}
