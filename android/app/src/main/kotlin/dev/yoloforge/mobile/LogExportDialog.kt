package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

internal class LogExportDialog(context: Context, private val export: (Boolean) -> Unit) :
    OptionPickerDialog(context) {
    private var anonymize by mutableStateOf(true)

    init {
        val title = context.getString(R.string.component_log_export)
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            PickerFrame(
                title,
                stringResource(R.string.component_log_export_details),
                metrics.heightPixels * .8f / metrics.density,
                {
                    Row(
                        Modifier.fillMaxWidth()
                            .padding(top = 12.dp)
                            .toggleable(
                                anonymize,
                                role = Role.Checkbox,
                                onValueChange = { anonymize = it },
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(anonymize, onCheckedChange = null)
                        Text(
                            stringResource(R.string.component_log_export_anonymize),
                            Modifier.padding(start = 12.dp),
                        )
                    }
                    Text(
                        stringResource(
                            if (anonymize) R.string.component_log_export_anonymized_hint
                            else R.string.component_log_export_raw_warning
                        ),
                        Modifier.weight(1f, fill = false)
                            .verticalScroll(rememberScrollState())
                            .padding(vertical = 12.dp),
                    )
                },
                {
                    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        TextButton(onClick = ::dismiss) {
                            Text(stringResource(android.R.string.cancel))
                        }
                        TextButton(onClick = ::accept) {
                            Text(stringResource(R.string.component_log_export_save))
                        }
                    }
                },
            )
        }
    }

    private fun accept() {
        if (!completion.claim()) return
        export(anonymize)
        dismiss()
    }
}
