package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

internal data class RunnerWorkLine(val text: String, val color: Int, val details: String?) {
    companion object {
        fun from(
            text: String,
            deliveryFailures: List<String>,
            readFailures: List<String>,
        ): RunnerWorkLine {
            val read = text == Infrastructure.OPENCODE_READ_NOTICE
            val delivery = text.startsWith(Infrastructure.RESULT_DELIVERY_PENDING + "\n")
            return RunnerWorkLine(
                text,
                when {
                    read ||
                        delivery ||
                        text.startsWith("Automatischer Wiederholungsversuch folgt.") ->
                        FactoryStyle.AMBER
                    text.startsWith("Fehlerhaft · ") -> FactoryStyle.RED
                    else -> FactoryStyle.TEXT
                },
                if (read || delivery)
                    (if (delivery) deliveryFailures else readFailures).joinToString("\n")
                else null,
            )
        }
    }
}

@Composable
internal fun RunnerWorkScreen(lines: List<RunnerWorkLine>) {
    Column {
        for (line in lines) {
            var open by remember(line.text) { mutableStateOf(false) }
            Column(Modifier.padding(vertical = 5.dp)) {
                IntentLiteralScreen(line.text, line.color)
                line.details?.let {
                    CollectionAction("Technische Details") { open = !open }
                    if (open) IntentLiteralScreen(it, FactoryStyle.MUTED)
                }
            }
        }
    }
}
