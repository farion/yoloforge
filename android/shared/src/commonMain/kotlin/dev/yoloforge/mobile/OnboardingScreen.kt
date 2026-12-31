package dev.yoloforge.mobile

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun OnboardingScreen(
    form: LoginFormState,
    submit: () -> Unit,
    cancel: () -> Unit,
    artwork: ImageBitmap?,
    noticeColor: (LoginNoticeKind) -> Int,
    statusIcon: @Composable (Int) -> Painter,
) {
    Column(Modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(96.dp)) {
            artwork?.let { Image(it, null, Modifier.matchParentSize()) }
        }
        OutlinedTextField(
            value = form.endpoint,
            onValueChange = form::editEndpoint,
            label = { Text("Factory-Adresse (HTTPS)") },
            enabled = !form.active,
            singleLine = true,
            keyboardOptions =
                KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
            isError = form.endpointError != null,
            supportingText = form.endpointError?.let { message -> { Text(message) } },
            modifier =
                Modifier.fillMaxWidth().semantics { contentDescription = "Factory-Adresse (HTTPS)" },
        )
        OutlinedTextField(
            value = form.secret,
            onValueChange = form::editSecret,
            label = { Text("Zugangsschlüssel") },
            enabled = !form.active,
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions =
                KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
            isError = form.secretError != null,
            supportingText = form.secretError?.let { message -> { Text(message) } },
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Zugangsschlüssel" },
        )
        ActionHelp("Anmelden", if (form.active) "Die Anmeldung läuft bereits." else null) {
            Button(
                onClick = submit,
                shape = FactoryControlShape,
                enabled = !form.active,
                modifier =
                    Modifier.fillMaxWidth().semantics {
                        contentDescription = "Anmelden"
                        stateDescription = if (form.active) "Die Anmeldung läuft bereits." else ""
                    },
            ) {
                Text("Anmelden")
            }
        }
        if (form.notice.text.isNotEmpty()) {
            val color = noticeColor(form.notice.kind)
            Row(
                Modifier.padding(vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }
            ) {
                Icon(statusIcon(color), null, Modifier.size(18.dp), tint = Color(color))
                Text(
                    form.notice.text,
                    Modifier.padding(start = 8.dp),
                    color = Color(color),
                    fontSize = 14.sp,
                )
            }
        }
        if (form.active)
            OutlinedButton(
                onClick = cancel,
                shape = FactoryControlShape,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Abbrechen")
            }
    }
}
