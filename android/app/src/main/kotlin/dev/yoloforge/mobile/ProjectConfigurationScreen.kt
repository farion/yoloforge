package dev.yoloforge.mobile

import android.graphics.Bitmap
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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

@Composable
internal fun ProjectInput(caption: String, hint: String, field: TextFieldState, error: String?) {
    OutlinedTextField(
        state = field,
        lineLimits = TextFieldLineLimits.SingleLine,
        label = { Text(caption) },
        placeholder = { Text(hint) },
        isError = error != null,
        supportingText = error?.let { { Text(it) } },
        modifier =
            Modifier.fillMaxWidth().padding(bottom = 14.dp).semantics { contentDescription = hint },
    )
}

@Composable
internal fun ProjectIdentityFields(state: ProjectIdentityState, creating: Boolean) {
    ProjectInput(
        if (creating) "Name" else "Projektname",
        "Name des Projekts",
        state.name,
        state.errors["name"],
    )
    ProjectInput(
        if (creating) "Projektkürzel" else "Kürzel",
        if (creating) "Leer lassen für ein automatisches Kürzel" else "z. B. PROJ",
        state.key,
        state.errors["key"],
    )
}

@Composable
internal fun ProjectEditorScreen(
    state: ProjectEditorState,
    models: (() -> Unit)? = null,
    values: () -> Unit,
) {
    Column {
        ProjectIdentityFields(state.identity, false)
        ProjectInput("Repository", "factory:managed", state.repository, state.errors["repository"])
        ProjectInput("Basisbranch", "main", state.branch, state.errors["branch"])
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text("Logs anderer Projekte und der Factory lesen", Modifier.weight(1f))
            Switch(
                checked = state.crossProjectLogs,
                onCheckedChange = { state.crossProjectLogs = it },
            )
        }
        CollectionAction("Werte und Secrets", values)
        if (models != null) CollectionAction("Models / Reasoning", models)
    }
}

@Composable
internal fun ProjectAddScreen(create: () -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        ProjectAddTile("Neues Projekt", R.drawable.ic_plus, null, Modifier.weight(1f), create)
        ProjectAddTile(
            "Lokalen Ordner importieren",
            R.drawable.ic_folder_simple,
            "Ein lokaler Ordnerimport benötigt Git und den lokalen Sync der Desktop-GUI.",
            Modifier.weight(1f),
            {},
        )
    }
}

@Composable
private fun ProjectAddTile(
    label: String,
    icon: Int,
    blocked: String?,
    modifier: Modifier,
    action: () -> Unit,
) {
    ActionHelp(label, blocked, modifier) {
        Column(
            Modifier.fillMaxWidth()
                .aspectRatio(1f)
                .background(Color(FactoryStyle.CONTROL), RoundedCornerShape(8.dp))
                .clickable(enabled = blocked == null, onClick = action)
                .padding(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Icon(painterResource(icon), null, Modifier.size(36.dp), tint = Color(FactoryStyle.TEXT))
            Text(label, Modifier.padding(top = 16.dp), color = Color(FactoryStyle.TEXT))
        }
    }
}

@Composable
internal fun ProjectCreationScreen(state: ProjectCreationState, chooseLogo: () -> Unit) {
    val logo = state.logo
    val preview by
        produceState<Bitmap?>(null, logo) {
            value =
                withContext(Dispatchers.IO) {
                    logo?.let { projectLogo(JSONObject().put("logo", it)) }
                }
        }
    Column {
        ProjectIdentityFields(state.identity, true)
        Text("Projektlogo (optional)", color = Color(FactoryStyle.TEXT))
        ProjectLogoScreen(preview, state.identity.name.text.toString(), 64.dp)
        if (state.logoLoading) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(20.dp))
                Text("Projektlogo wird geladen …", color = Color(FactoryStyle.BLUE))
            }
        }
        TextButton(onClick = chooseLogo, enabled = !state.logoLoading) {
            Text(if (logo == null) "Bild auswählen …" else "Bild ersetzen …")
        }
        if (logo != null)
            TextButton(onClick = { state.logo = null }, enabled = !state.logoLoading) {
                Text("Projektlogo entfernen")
            }
        state.logoError?.let { Text(it, color = Color(FactoryStyle.RED)) }
        Text(
            "PNG, JPEG, WebP oder GIF · wird mittig quadratisch zugeschnitten.",
            color = Color(FactoryStyle.MUTED),
        )
    }
}

@Composable
internal fun ProjectLocalCopyNotice() {
    Column {
        for (text in
            listOf(
                "Möchtest du eine lokale Kopie anlegen?",
                "Runner arbeiten für die Factory in eigenen Arbeitsverzeichnissen. Diese sind nicht für den direkten Zugriff durch Nutzer gedacht.",
                "Wenn du selbst direkt am Projekt arbeiten möchtest, brauchst du eine lokale Kopie. Sie wird automatisch synchronisiert; deine lokalen Commits werden automatisch in die Factory übernommen.",
                "Lokale Git-Kopien werden in der Desktop-GUI angelegt und synchronisiert. Die Android-App hat keinen lokalen Git-Sync. Du kannst das Projekt jetzt ohne lokale Kopie anlegen und sie später am Desktop hinzufügen.",
            )) Text(text, Modifier.padding(vertical = 5.dp), color = Color(FactoryStyle.TEXT))
    }
}
