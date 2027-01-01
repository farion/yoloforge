package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

@Composable
private fun ProjectInput(caption: String, hint: String, field: TextFieldState, error: String?) {
    val localizedHint = settingsLabel(hint)
    OutlinedTextField(
        state = field,
        lineLimits = TextFieldLineLimits.SingleLine,
        label = { SettingsText(caption) },
        placeholder = { Text(localizedHint) },
        isError = error != null,
        supportingText = error?.let { { SettingsText(it) } },
        modifier =
            Modifier.fillMaxWidth().padding(bottom = 14.dp).semantics {
                contentDescription = localizedHint
            },
    )
}

@Composable
private fun ProjectIdentityFields(state: ProjectIdentityState, creating: Boolean) {
    ProjectInput(
        if (creating) "Name" else "Projektname",
        "Name des Projekts",
        state.name,
        state.error(ProjectConfigurationField.Name),
    )
    ProjectInput(
        if (creating) "Projektkürzel" else "Kürzel",
        if (creating) "Leer lassen für ein automatisches Kürzel" else "z. B. PROJ",
        state.key,
        state.error(ProjectConfigurationField.Key),
    )
}

@Composable
fun ProjectEditorScreen(state: ProjectEditorState, actions: @Composable () -> Unit) {
    Column {
        ProjectIdentityFields(state.identity, false)
        ProjectInput(
            "Repository",
            "factory:managed",
            state.repository,
            state.error(ProjectConfigurationField.Repository),
        )
        ProjectInput(
            "Basisbranch",
            "main",
            state.branch,
            state.error(ProjectConfigurationField.Branch),
        )
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(settingsLabel("Logs anderer Projekte und der Factory lesen"), Modifier.weight(1f))
            Switch(
                checked = state.crossProjectLogs,
                onCheckedChange = { state.crossProjectLogs = it },
            )
        }
        actions()
    }
}

@Composable
fun ProjectAddScreen(createIcon: Painter, folderIcon: Painter, create: () -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        ProjectAddTile("Neues Projekt", createIcon, null, Modifier.weight(1f), create)
        ProjectAddTile(
            "Lokalen Ordner importieren",
            folderIcon,
            "Ein lokaler Ordnerimport benötigt Git und den lokalen Sync der Desktop-GUI.",
            Modifier.weight(1f),
            {},
        )
    }
}

@Composable
private fun ProjectAddTile(
    label: String,
    icon: Painter,
    blocked: String?,
    modifier: Modifier,
    action: () -> Unit,
) {
    ActionHelp(label, blocked, modifier) {
        Column(
            Modifier.fillMaxWidth()
                .aspectRatio(1f)
                .background(Color(FactoryColors.CONTROL), RoundedCornerShape(8.dp))
                .clickable(enabled = blocked == null, onClick = action)
                .padding(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Icon(icon, null, Modifier.size(36.dp), tint = Color(FactoryColors.TEXT))
            Text(label, Modifier.padding(top = 16.dp), color = Color(FactoryColors.TEXT))
        }
    }
}

@Composable
fun ProjectCreationScreen(
    state: ProjectCreationState,
    preview: ImageBitmap?,
    chooseLogo: () -> Unit,
) {
    val logo = state.logo
    Column {
        ProjectIdentityFields(state.identity, true)
        Text("Projektlogo (optional)", color = Color(FactoryColors.TEXT))
        ProjectLogoScreen(preview, state.identity.name.text.toString(), 64.dp)
        if (state.logoLoading) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(20.dp))
                Text("Projektlogo wird geladen …", color = Color(FactoryColors.BLUE))
            }
        }
        TextButton(onClick = chooseLogo, enabled = !state.logoLoading) {
            Text(if (logo == null) "Bild auswählen …" else "Bild ersetzen …")
        }
        if (logo != null)
            TextButton(onClick = state::removeLogo, enabled = !state.logoLoading) {
                Text("Projektlogo entfernen")
            }
        state.logoError?.let { Text(it, color = Color(FactoryColors.RED)) }
        Text(
            "PNG, JPEG, WebP oder GIF · wird mittig quadratisch zugeschnitten.",
            color = Color(FactoryColors.MUTED),
        )
    }
}

@Composable
fun ProjectLocalCopyNotice(platformNote: String) {
    Column {
        for (text in
            listOf(
                "Möchtest du eine lokale Kopie anlegen?",
                "Runner arbeiten für die Factory in eigenen Arbeitsverzeichnissen. Diese sind nicht für den direkten Zugriff durch Nutzer gedacht.",
                "Wenn du selbst direkt am Projekt arbeiten möchtest, brauchst du eine lokale Kopie. Sie wird automatisch synchronisiert; deine lokalen Commits werden automatisch in die Factory übernommen.",
                platformNote,
            )) Text(text, Modifier.padding(vertical = 5.dp), color = Color(FactoryColors.TEXT))
    }
}

@Composable
fun ProjectConfigurationFooter(
    caption: String,
    next: () -> Unit,
    back: (() -> Unit)?,
    enabled: Boolean,
) {
    HorizontalDivider(color = Color(FactoryColors.LINE))
    Row(
        Modifier.fillMaxWidth()
            .background(Color(FactoryColors.SHELL))
            .padding(horizontal = 14.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.End,
    ) {
        if (back != null) TextButton(onClick = back) { Text("Zurück") }
        Button(onClick = next, shape = FactoryControlShape, enabled = enabled) { Text(caption) }
    }
}
