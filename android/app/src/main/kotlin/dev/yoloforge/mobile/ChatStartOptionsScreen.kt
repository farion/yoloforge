package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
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
) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        if (state.fixedRunner) {
            Column {
                Text("Runner", style = MaterialTheme.typography.labelMedium)
                Text(state.runners[state.runner], Modifier.heightIn(min = 48.dp).padding(top = 12.dp))
            }
        } else StartPicker("Runner", state.runners, state.runner, selectRunner)
        StartPicker("Modell", state.models, state.model, selectModel)
        Column {
            Text(stringResource(R.string.session_mcps), style = MaterialTheme.typography.labelMedium)
            TextButton(
                onClick = openMcps,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                    .semantics { contentDescription = "MCPs" },
            ) {
                Text(stringResource(R.string.select_mcps))
            }
        }
    }
}

@Composable
private fun StartPicker(label: String, choices: List<String>, index: Int, select: (Int) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Column {
        Text(label, style = MaterialTheme.typography.labelMedium)
        TextButton(
            onClick = { expanded = true },
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics { contentDescription = label },
        ) { Text(choices[index]) }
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
