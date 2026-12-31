package dev.yoloforge.mobile

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.ViewModel

/** Separate Factory endpoints never share an unsaved topic draft. */
internal class PushSettingsViewModel : ViewModel() {
    private val drafts = HashMap<String, TextFieldState>()

    fun draft(base: String, saved: String): TextFieldState =
        drafts.getOrPut(base) { TextFieldState(saved) }
}

@Composable
internal fun PushSettingsInput(state: TextFieldState) {
    val title = "ntfy-Topic-Adresse (HTTPS)"
    OutlinedTextField(
        state,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = title },
        label = { Text(title) },
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
    )
}
