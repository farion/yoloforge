package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp

internal class ConfirmationDialog(
    context: Context,
    title: String,
    message: String,
    action: String,
    private val confirm: () -> Unit,
) : OptionPickerDialog(context) {
    override val maxWidthDp = 488
    private var enabled by mutableStateOf(true)

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            ConfirmationScreen(
                title,
                message,
                action,
                enabled,
                null,
                metrics.heightPixels * .8f / metrics.density,
                ::dismiss,
                ::accept,
            )
        }
    }

    fun setActionEnabled(enabled: Boolean) {
        this.enabled = enabled
    }

    private fun accept() {
        if (!enabled || !completion.claim()) return
        confirm()
        dismiss()
    }
}

@Composable
internal fun ConfirmationScreen(
    title: String,
    message: String,
    action: String,
    enabled: Boolean,
    blocked: String?,
    maxHeight: Float,
    dismiss: () -> Unit,
    accept: () -> Unit,
    fields: @Composable () -> Unit = {},
) {
    Surface(shape = MaterialTheme.shapes.extraLarge) {
        Column(
            Modifier.fillMaxWidth().heightIn(max = maxHeight.dp).testTag("confirmation-dialog")
        ) {
            Row(
                Modifier.fillMaxWidth().padding(start = 12.dp, top = 12.dp, end = 24.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = dismiss) {
                    Icon(painterResource(R.drawable.ic_arrow_left), "Zurück")
                }
                Text(
                    title,
                    Modifier.weight(1f).semantics { heading() },
                    style = MaterialTheme.typography.headlineSmall,
                )
            }
            Column(
                Modifier.weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .padding(start = 24.dp, top = 8.dp, end = 24.dp, bottom = 8.dp)
            ) {
                Text(message)
                fields()
            }
            FlowRow(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.End,
            ) {
                TextButton(onClick = dismiss) { Text("Abbrechen") }
                ActionHelp(title, blocked) {
                    TextButton(
                        onClick = accept,
                        enabled = enabled,
                        modifier =
                            Modifier.semantics {
                                contentDescription = title
                                if (blocked != null) stateDescription = blocked
                            },
                    ) {
                        Text(action)
                    }
                }
            }
        }
    }
}
