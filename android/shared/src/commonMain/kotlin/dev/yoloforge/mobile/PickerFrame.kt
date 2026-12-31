package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun PickerFrame(
    title: String,
    description: String?,
    maxHeight: Float,
    body: @Composable ColumnScope.() -> Unit,
    footer: @Composable () -> Unit,
) {
    Surface(shape = MaterialTheme.shapes.extraLarge) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(max = maxHeight.dp)
                .testTag("option-picker-dialog")
                .padding(24.dp)
        ) {
            Text(
                title,
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineSmall,
            )
            if (description != null)
                Text(
                    description,
                    Modifier.padding(top = 12.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 14.sp,
                )
            body()
            footer()
        }
    }
}

@Composable
fun PickerButtons(
    cancel: () -> Unit,
    save: (() -> Unit)?,
    enabled: Boolean = true,
    cancelLabel: String = "Abbrechen",
) {
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        TextButton(onClick = cancel) { Text(cancelLabel) }
        if (save != null) TextButton(onClick = save, enabled = enabled) { Text("Speichern") }
    }
}

@Composable
fun OptionMessageScreen(
    title: String,
    message: AnnotatedString,
    buttonLabel: String,
    maxHeight: Float,
    dismiss: () -> Unit,
) {
    PickerFrame(
        title,
        null,
        maxHeight,
        {
            Text(
                message,
                Modifier.weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .padding(top = 12.dp),
            )
        },
        { PickerButtons(dismiss, null, cancelLabel = buttonLabel) },
    )
}
