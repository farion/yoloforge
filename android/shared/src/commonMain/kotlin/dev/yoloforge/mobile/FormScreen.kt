package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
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
internal fun FormCheck(
    checked: Boolean,
    modifier: Modifier = Modifier,
    label: String? = null,
    enabled: Boolean = true,
    minHeight: Dp = 48.dp,
    labelPadding: Dp = 0.dp,
    change: (Boolean) -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = minHeight)
            .toggleable(checked, enabled = enabled, role = Role.Checkbox, onValueChange = change),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked, onCheckedChange = null, enabled = enabled)
        if (label != null) Text(label, Modifier.padding(start = labelPadding))
    }
}

@Composable
private fun FormText(field: FormFieldUi, placeholder: String) {
    FormTextInput(
        field.text,
        { field.text = it },
        field.key,
        placeholder = placeholder,
        singleLine = field.numeric,
    )
}

@Composable
internal fun FormTextInput(
    value: String,
    change: (String) -> Unit,
    description: String,
    modifier: Modifier = Modifier,
    label: String? = null,
    placeholder: String? = null,
    enabled: Boolean = true,
    error: String? = null,
    singleLine: Boolean = false,
    minLines: Int = 1,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    OutlinedTextField(
        value,
        onValueChange = change,
        modifier =
            Modifier.fillMaxWidth().then(modifier).semantics { contentDescription = description },
        enabled = enabled,
        label = label?.let { { Text(it) } },
        placeholder = placeholder?.let { { Text(it) } },
        supportingText = error?.let { { Text(it) } },
        isError = error != null,
        singleLine = singleLine,
        minLines = minLines,
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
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
