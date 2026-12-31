package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource

/** Java boundary has no Spinner or mutable widget-derived selection. */
internal class ChatStartOptionsView
private constructor(
    parent: LinearLayout,
    runners: List<String>,
    runner: Int,
    fixedRunner: Boolean,
    models: List<String>,
    model: Int,
    private val modelSelected: (Int) -> Unit,
    private val openMcps: () -> Unit,
) {
    private var state by
        mutableStateOf(
            ChatStartOptionsUiState(runners.toList(), runner, fixedRunner, models.toList(), model)
        )
    private var reasoningSelected: (Int) -> Unit = {}

    fun reasoning(choices: List<String>, index: Int, enabled: Boolean, select: (Int) -> Unit) {
        reasoningSelected = select
        state = state.copy(reasonings = choices, reasoning = index, reasoningEnabled = enabled)
    }

    init {
        require(runners.isNotEmpty() && runner in runners.indices)
        require(models.isNotEmpty() && model in models.indices)
        val view =
            ComposeView(parent.context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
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
                    modelSelected(it)
                },
                openMcps = { openMcps() },
                selectReasoning = {
                    state = state.copy(reasoning = it)
                    reasoningSelected(it)
                },
            )
        }
    }

    companion object {
        fun create(
            parent: LinearLayout,
            runners: List<String>,
            runner: Int,
            fixedRunner: Boolean,
            models: List<String>,
            model: Int,
            modelSelected: (Int) -> Unit,
            openMcps: () -> Unit,
        ): ChatStartOptionsView =
            ChatStartOptionsView(
                parent,
                runners,
                runner,
                fixedRunner,
                models,
                model,
                modelSelected,
                openMcps,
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
    ChatStartOptions(
        state,
        selectRunner,
        selectModel,
        openMcps,
        selectReasoning,
        stringResource(R.string.session_mcps),
        startPickerStyle(),
    )
}

@Composable
internal fun startPickerStyle() =
    StartPickerStyle(painterResource(R.drawable.ic_caret_down), Color(FactoryStyle.CONTROL))
