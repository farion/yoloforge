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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

@Composable
fun FormScreen(form: FormState) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        for (field in form.fields) if (form.visible(field)) {
            androidx.compose.runtime.key(field.key) {
                Column {
                    Text(if (field.required) "${field.title} *" else field.title)
                    if (field.description.isNotEmpty()) Text(field.description)
                    when {
                        field.type == "boolean" ->
                            FormCheck(
                                field.checked,
                                Modifier.semantics { contentDescription = field.title },
                            ) {
                                field.checked = it
                            }
                        field.picker ->
                            FormDropdown(
                                field.title,
                                field.options.map { it.label },
                                field.options[field.index].label,
                                Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                field::select,
                            )
                        field.multiple -> {
                            for ((index, option) in field.options.withIndex()) {
                                FormCheck(index in field.selected, label = option.label) {
                                    field.select(index)
                                }
                            }
                            if (field.customValues) FormText(field, "Weitere Werte, einer je Zeile")
                        }
                        else -> {
                            FormText(field, field.key)
                            for ((index, option) in field.options.withIndex()) {
                                TextButton(onClick = { field.select(index) }) { Text(option.label) }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun FormCheck(
    checked: Boolean,
    modifier: Modifier = Modifier,
    label: String? = null,
    change: (Boolean) -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .toggleable(checked, role = Role.Checkbox, onValueChange = change),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked, onCheckedChange = null)
        if (label != null) Text(label)
    }
}

@Composable
private fun FormText(field: FormFieldUi, placeholder: String) {
    OutlinedTextField(
        field.text,
        onValueChange = { field.text = it },
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = field.key },
        placeholder = { Text(placeholder) },
        singleLine = field.numeric,
    )
}

@Composable
internal fun FormDropdown(
    title: String,
    choices: List<String>,
    caption: String,
    modifier: Modifier,
    select: (Int) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Column {
        TextButton(
            onClick = { expanded = true },
            modifier = modifier.semantics { contentDescription = title },
        ) {
            Text(caption)
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for ((position, label) in choices.withIndex()) DropdownMenuItem(
                text = { Text(label) },
                onClick = {
                    expanded = false
                    select(position)
                },
            )
        }
    }
}
