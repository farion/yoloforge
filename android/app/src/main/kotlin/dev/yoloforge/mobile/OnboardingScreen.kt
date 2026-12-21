package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.IOException

@Composable
internal fun OnboardingScreen(connect: () -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        Text("Wie möchtest du deine Factory nutzen?", color = Color(FactoryStyle.TEXT))
        val wide = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() >= 600.dp }
        if (wide) Row {
            OnboardingTile(true, Modifier.weight(1f), connect)
            OnboardingTile(false, Modifier.weight(1f), connect)
        } else {
            OnboardingTile(true, Modifier.fillMaxWidth(), connect)
            OnboardingTile(false, Modifier.fillMaxWidth(), connect)
        }
    }
}

@Composable
private fun OnboardingTile(local: Boolean, modifier: Modifier, connect: () -> Unit) {
    val title = if (local) "Lokale Factory starten" else "Mit laufender Factory verbinden"
    val description = if (local)
        "Lokale Factories laufen auf einem Desktop-Rechner. Starte dort YoloForge und verbinde dich anschließend hier."
    else "Adresse und Zugangsschlüssel einer bestehenden Factory eingeben."
    Column(modifier.padding(horizontal = 4.dp, vertical = 6.dp)
        .background(Color(FactoryStyle.INPUT), RoundedCornerShape(4.dp))
        .then(if (local) Modifier else Modifier.clickable(onClick = connect))
        .padding(16.dp)) {
        OnboardingArtwork(if (local) "local-factory.png" else "connect-factory.png", Modifier.fillMaxWidth().height(150.dp))
        Text(title, color = Color(FactoryStyle.TEXT), fontSize = 18.sp, fontWeight = FontWeight.Bold)
        Text(description, color = Color(FactoryStyle.MUTED), fontSize = 14.sp)
    }
}

@Composable
internal fun OnboardingArtwork(asset: String, modifier: Modifier) {
    val assets = LocalContext.current.assets
    val bitmap by produceState<Bitmap?>(null, asset, assets) {
        value = withContext(Dispatchers.IO) {
            try { assets.open("onboarding/$asset").use { BitmapFactory.decodeStream(it) } }
            catch (failure: IOException) {
                Log.w("YoloForge", "Factory artwork could not be loaded", failure)
                null
            }
        }
    }
    Box(modifier) {
        bitmap?.let { Image(it.asImageBitmap(), null, Modifier.matchParentSize()) }
    }
}

@Composable
internal fun LoginScreen(form: LoginFormState, submit: () -> Unit, cancel: () -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        OnboardingArtwork("connect-factory.png", Modifier.fillMaxWidth().height(96.dp))
        OutlinedTextField(
            value = form.endpoint, onValueChange = form::editEndpoint,
            label = { Text("Factory-Adresse (HTTPS)") }, enabled = !form.active, singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
            isError = form.endpointError != null,
            supportingText = form.endpointError?.let { message -> { Text(message) } },
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Factory-Adresse (HTTPS)" },
        )
        OutlinedTextField(
            value = form.secret, onValueChange = form::editSecret,
            label = { Text("Zugangsschlüssel") }, enabled = !form.active, singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
            isError = form.secretError != null,
            supportingText = form.secretError?.let { message -> { Text(message) } },
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Zugangsschlüssel" },
        )
        ActionHelp("Anmelden", if (form.active) "Die Anmeldung läuft bereits." else null) {
            Button(onClick = submit, enabled = !form.active, modifier = Modifier.fillMaxWidth().semantics {
                contentDescription = "Anmelden"
                stateDescription = if (form.active) "Die Anmeldung läuft bereits." else ""
            }) { Text("Anmelden") }
        }
        if (form.notice.text.isNotEmpty()) {
            val color = when (form.notice.kind) {
                LoginNoticeKind.WORKING -> FactoryStyle.BLUE
                LoginNoticeKind.WAITING -> FactoryStyle.AMBER
                LoginNoticeKind.ERROR -> FactoryStyle.RED
                LoginNoticeKind.NONE -> FactoryStyle.MUTED
            }
            Row(Modifier.padding(vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
                Icon(painterResource(FactoryStyle.statusIcon(color)), null, Modifier.size(18.dp), tint = Color(color))
                Text(form.notice.text, Modifier.padding(start = 8.dp), color = Color(color), fontSize = 14.sp)
            }
        }
        if (form.active) OutlinedButton(onClick = cancel, modifier = Modifier.fillMaxWidth()) { Text("Abbrechen") }
    }
}
