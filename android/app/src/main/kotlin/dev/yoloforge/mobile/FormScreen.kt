package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

@Composable
internal fun FormScreen(
    fields: List<FormFieldUi>,
    text: (String, String) -> Unit,
    check: (String, Boolean) -> Unit,
    select: (String, Int) -> Unit,
) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        for (field in fields) if (field.visible) {
            androidx.compose.runtime.key(field.key) {
                Column {
                    Text(
                        if (field.required)
                            stringResource(R.string.required_field_title, field.title)
                        else field.title
                    )
                    if (field.description.isNotEmpty()) Text(field.description)
                    when (field.mode) {
                        FormFieldUi.Mode.BOOLEAN -> {
                            Row(
                                Modifier.fillMaxWidth()
                                    .heightIn(min = 48.dp)
                                    .semantics { contentDescription = field.title }
                                    .toggleable(
                                        field.checked,
                                        role = Role.Checkbox,
                                        onValueChange = { check(field.key, it) },
                                    ),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Checkbox(field.checked, onCheckedChange = null)
                            }
                        }
                        FormFieldUi.Mode.PICKER -> FormPicker(field, select)
                        FormFieldUi.Mode.MULTISELECT -> {
                            for ((index, option) in field.options.withIndex()) {
                                Row(
                                    Modifier.fillMaxWidth()
                                        .heightIn(min = 48.dp)
                                        .toggleable(
                                            option.selected,
                                            role = Role.Checkbox,
                                            onValueChange = { select(field.key, index) },
                                        ),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Checkbox(option.selected, onCheckedChange = null)
                                    Text(option.label)
                                }
                            }
                            if (field.custom) FormText(field, "Weitere Werte, einer je Zeile", text)
                        }
                        FormFieldUi.Mode.TEXT -> {
                            FormText(field, field.key, text)
                            for ((index, option) in field.options.withIndex()) {
                                TextButton(onClick = { select(field.key, index) }) {
                                    Text(option.label)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun FormText(field: FormFieldUi, placeholder: String, text: (String, String) -> Unit) {
    OutlinedTextField(
        field.text,
        onValueChange = { text(field.key, it) },
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = field.key },
        placeholder = { Text(placeholder) },
        singleLine = field.type == "integer" || field.type == "number",
    )
}

@Composable
private fun FormPicker(field: FormFieldUi, select: (String, Int) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Column {
        TextButton(
            onClick = { expanded = true },
            modifier =
                Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics {
                    contentDescription = field.title
                },
        ) {
            Text(field.options.firstOrNull { it.selected }?.label.orEmpty())
        }
        DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
            for ((index, option) in field.options.withIndex()) {
                DropdownMenuItem(
                    text = { Text(option.label) },
                    onClick = {
                        expanded = false
                        select(field.key, index)
                    },
                )
            }
        }
    }
}
