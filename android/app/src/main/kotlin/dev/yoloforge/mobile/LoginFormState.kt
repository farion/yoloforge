package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.input.TextFieldValue

internal enum class LoginNoticeKind {
    NONE,
    WORKING,
    WAITING,
    ERROR,
}

internal data class LoginNotice(
    val text: String = "",
    val kind: LoginNoticeKind = LoginNoticeKind.NONE,
)

/** Not a data class: accidental diagnostic formatting must not print the secret. */
internal class LoginRequest(val endpoint: String, val secret: String)

/**
 * Ephemeral form state, intentionally absent from SavedStateHandle, Bundles and rememberSaveable.
 */
internal class LoginFormState(previousEndpoint: String = "") {
    var endpoint by mutableStateOf(TextFieldValue(previousEndpoint))
        private set

    var secret by mutableStateOf(TextFieldValue())
        private set

    var endpointError by mutableStateOf<String?>(null)
        private set

    var secretError by mutableStateOf<String?>(null)
        private set

    var active by mutableStateOf(false)
    var notice by mutableStateOf(LoginNotice())

    fun editEndpoint(value: TextFieldValue) {
        if (active) return
        endpoint = value
        endpointError = null
    }

    fun editSecret(value: TextFieldValue) {
        if (active) return
        secret = value
        secretError = null
    }

    fun invalidEndpoint() {
        endpointError = "Gültige Factory-Adresse eingeben."
    }

    fun request(): LoginRequest? {
        if (active) return null
        endpointError = null
        secretError = null
        if (TextPolicy.trim(endpoint.text).isEmpty()) {
            endpointError = "Factory-Adresse eingeben"
            return null
        }
        val token = TextPolicy.trim(secret.text)
        if (token.isEmpty()) {
            secretError = "Zugangsschlüssel eingeben"
            return null
        }
        return LoginRequest(endpoint.text, token)
    }
}
