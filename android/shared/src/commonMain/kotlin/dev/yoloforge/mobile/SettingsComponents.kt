package dev.yoloforge.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp

typealias SettingsSecretInput = @Composable (@Composable () -> Unit) -> Unit

val LocalSettingsSecretInput = staticCompositionLocalOf<SettingsSecretInput> { { it() } }

@Composable
fun AdministrationOverview(
    projectName: String?,
    summary: (AdministrationSection) -> String?,
    icon: @Composable (AdministrationSection) -> Painter,
    open: (AdministrationSection) -> Unit,
) {
    val sections =
        if (projectName == null) AdministrationSection.factory else AdministrationSection.project
    SettingsColumn {
        projectName?.let { Text(it, style = MaterialTheme.typography.titleLarge) }
        var group: String? = null
        sections.forEach { section ->
            if (group != section.group) {
                SettingsHeading(section.group)
                group = section.group
            }
            SettingsLink(
                settingsLabel(section.title),
                summary(section) ?: settingsLabel(section.summary),
                icon(section),
            ) {
                open(section)
            }
        }
    }
}

@Composable
fun SettingsColumn(content: @Composable () -> Unit) {
    Column(
        Modifier.widthIn(max = 840.dp)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        content()
    }
}

@Composable
fun SettingsHeading(title: String) {
    Text(
        settingsLabel(title),
        Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
fun SettingsLink(title: String, summary: String, icon: Painter? = null, open: () -> Unit) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(summary) },
        leadingContent = icon?.let { { Icon(it, null) } },
        modifier = Modifier.fillMaxWidth().clickable(onClick = open).heightIn(min = 64.dp),
    )
}

@Composable
fun SettingsToggle(title: String, summary: String, checked: Boolean, change: (Boolean) -> Unit) {
    ListItem(
        headlineContent = { SettingsText(title) },
        supportingContent = { SettingsText(summary) },
        trailingContent = { Switch(checked, change) },
        modifier = Modifier.fillMaxWidth().clickable { change(!checked) },
    )
}

@Composable
fun SettingsCheck(title: String, checked: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable { change(!checked) }.padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked, change)
        Text(title, Modifier.weight(1f).padding(start = 8.dp))
    }
}

@Composable
fun SettingsInput(
    title: String,
    value: String,
    change: (String) -> Unit,
    secret: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    help: String? = null,
) {
    val input: @Composable () -> Unit = {
        OutlinedTextField(
            value,
            change,
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            label = { SettingsText(title) },
            supportingText = help?.let { { SettingsText(it) } },
            visualTransformation =
                if (secret) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions =
                KeyboardOptions(keyboardType = if (secret) KeyboardType.Password else keyboard),
            singleLine = secret || keyboard == KeyboardType.Number || keyboard == KeyboardType.Uri,
        )
    }
    if (secret) LocalSettingsSecretInput.current(input) else input()
}

@Composable
fun <T> SettingsChoice(
    title: String,
    value: T,
    options: List<T>,
    label: (T) -> String,
    change: (T) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    SettingsLink(settingsLabel(title), label(value)) { expanded = true }
    if (expanded) {
        AlertDialog(
            onDismissRequest = { expanded = false },
            title = { SettingsText(title) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    options.forEach { option ->
                        Row(
                            Modifier.fillMaxWidth().clickable {
                                change(option)
                                expanded = false
                            },
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(option == value, null)
                            Text(label(option), Modifier.padding(start = 12.dp))
                        }
                    }
                }
            },
            confirmButton = { TextButton({ expanded = false }) { SettingsText("Abbrechen") } },
        )
    }
}

@Composable
fun SettingsConfirmation(title: String, message: String, cancel: () -> Unit, confirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = cancel,
        title = { SettingsText(title) },
        text = { SettingsText(message) },
        confirmButton = { TextButton(confirm) { SettingsText("Bestätigen") } },
        dismissButton = { TextButton(cancel) { SettingsText("Abbrechen") } },
    )
}

@Composable
fun SettingsSaveFooter(changed: Boolean, busy: Boolean, error: String?, save: () -> Unit) {
    HorizontalDivider()
    error?.let { Text(it, Modifier.padding(16.dp), color = MaterialTheme.colorScheme.error) }
    Row(Modifier.fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.End) {
        TextButton(save, enabled = changed && !busy) {
            SettingsText(if (busy) "Wird gespeichert …" else "Speichern")
        }
    }
}
