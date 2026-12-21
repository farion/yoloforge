package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import dev.yoloforge.mobile.MainActivity.SignInAttempt
import org.json.JSONArray

internal fun MainActivity.onboarding(previousEndpoint: String?) {
    resetSignInState()
    screen("Willkommen bei YoloForge")
    val content = ComposeView(this).apply {
        setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
        setContent { YoloTheme { OnboardingScreen { login(previousEndpoint) } } }
    }
    page!!.addView(content, LinearLayout.LayoutParams(-1, -2))
}

internal fun MainActivity.resetSignInState() {
    if (liveConversation != null) {
        liveConversation!!.close()
        liveConversation = null
    }
    conversationModel.clear()
    providerUsageRows = JSONArray()
    providerUsageLoading = false
    providerUsageError = null
    providerUsagePolled = 0
    providerUsageRequest++
    stopSnapshotEvents()
    synchronized(this) {
        activeApi = null
        activeApiBase = null
        activeApiToken = null
    }
    connectionWatch++
    connectionHandler.removeCallbacks(connectionProbe)
    if (foreground) connectionHandler.postDelayed(connectionProbe, 10000)
    infrastructureObservations.clear()
    componentLog = ComponentLog(componentLog)
    online = false
    connecting = false
    wasConnected = false
    lastConnectionFailure = null
    documents.clearExport()
}

internal fun MainActivity.login(previousEndpoint: String? = "") {
    resetSignInState()
    screen("Anmeldung", Runnable { onboarding(previousEndpoint) }, null)
    val form = LoginFormState(previousEndpoint.orEmpty())
    val content = ComposeView(this).apply {
        setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
        setContent { YoloTheme { LoginScreen(form, { submitSignIn(form) }, { cancelSignIn() }) } }
    }
    page!!.addView(content, LinearLayout.LayoutParams(-1, -2))
}

internal fun MainActivity.submitSignIn(form: LoginFormState) {
    if (signInAttempt != null) return
    val request = form.request() ?: return
    try {
        signInAttempt = SignInAttempt(Api(request.endpoint, request.secret), request.secret, form)
    } catch (failure: Exception) {
        form.invalidEndpoint()
        return
    }
    signInAttempt!!.active(true)
    signInAttempt!!.run()
}

internal fun MainActivity.cancelSignIn() {
    val attempt = signInAttempt ?: return
    recordGuiLog(componentLog, "Factory-Verbindungsaufbau abgebrochen.")
    attempt.finish("")
}
