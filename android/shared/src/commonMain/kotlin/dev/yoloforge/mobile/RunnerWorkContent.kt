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

@Composable
fun RunnerWorkScreen(lines: List<RunnerWorkLine>) {
    Column {
        for (line in lines) {
            var open by remember(line.text) { mutableStateOf(false) }
            Column(Modifier.padding(vertical = 5.dp)) {
                IntentLiteralScreen(line.text, line.color)
                line.details?.let {
                    CollectionAction("Technische Details") { open = !open }
                    if (open) IntentLiteralScreen(it, FactoryColors.MUTED)
                }
            }
        }
    }
}
