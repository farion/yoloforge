package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

val FactoryControlShape = RoundedCornerShape(4.dp)

data class StartPickerStyle(val caret: Painter, val containerColor: Color)

data class ChatStartOptionsUiState(
    val runners: List<String>,
    val runner: Int,
    val fixedRunner: Boolean,
    val models: List<String>,
    val model: Int,
    val reasonings: List<String> = listOf("Erben", "Modellstandard"),
    val reasoning: Int = 0,
    val reasoningEnabled: Boolean = false,
)

@Composable
fun ChatStartOptions(
    state: ChatStartOptionsUiState,
    selectRunner: (Int) -> Unit,
    selectModel: (Int) -> Unit,
    openMcps: () -> Unit,
    selectReasoning: (Int) -> Unit,
    mcpsLabel: String,
    style: StartPickerStyle,
) {
    BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        val stacked = maxWidth < 508.dp
        val controls: @Composable () -> Unit = {
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                if (state.fixedRunner) {
                    Text(
                        "Runner: ${state.runners[state.runner]}",
                        Modifier.heightIn(min = 48.dp).padding(12.dp),
                    )
                } else StartPicker(style, "Runner", state.runners, state.runner, selectRunner)
            }
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                StartPicker(style, "Modell", state.models, state.model, selectModel)
            }
            Box(Modifier.width(if (stacked) 220.dp else 132.dp)) {
                StartPicker(
                    style,
                    "Reasoning",
                    state.reasonings,
                    state.reasoning,
                    selectReasoning,
                    state.reasoningEnabled,
                )
            }
            Box(Modifier.width(if (stacked) 220.dp else 88.dp)) {
                StartControl(style, "MCPs", mcpsLabel, openMcps)
            }
        }
        if (stacked)
            Column(
                Modifier.widthIn(max = 220.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                controls()
            }
        else
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                controls()
            }
    }
}

@Composable
private fun StartControl(
    style: StartPickerStyle,
    label: String,
    value: String,
    click: () -> Unit,
    enabled: Boolean = true,
) {
    Button(
        onClick = click,
        shape = FactoryControlShape,
        enabled = enabled,
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        colors =
            ButtonDefaults.buttonColors(
                containerColor = style.containerColor,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ),
        modifier =
            Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics { contentDescription = label },
    ) {
        Text(value, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Icon(style.caret, contentDescription = null)
    }
}

@Composable
private fun StartPicker(
    style: StartPickerStyle,
    label: String,
    choices: List<String>,
    index: Int,
    select: (Int) -> Unit,
    enabled: Boolean = true,
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        StartControl(style, label, choices[index], { expanded = true }, enabled)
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

@Composable
fun ModelOptionsScreen(
    title: String,
    description: String?,
    maxHeight: Float,
    style: StartPickerStyle,
    models: List<String>,
    model: Int,
    reasonings: List<String>,
    reasoning: Int,
    reasoningEnabled: Boolean,
    selectModel: (Int) -> Unit,
    selectReasoning: (Int) -> Unit,
    cancel: () -> Unit,
    save: () -> Unit,
) {
    PickerFrame(
        title,
        description,
        maxHeight,
        {
            Column(
                Modifier.padding(top = 12.dp, bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Modell")
                StartPicker(style, "Modell", models, model, selectModel)
                Text("Reasoning")
                StartPicker(
                    style,
                    "Reasoning",
                    reasonings,
                    reasoning,
                    selectReasoning,
                    reasoningEnabled,
                )
            }
        },
        { PickerButtons(cancel, save) },
    )
}
