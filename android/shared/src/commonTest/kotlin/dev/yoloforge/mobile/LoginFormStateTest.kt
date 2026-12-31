package dev.yoloforge.mobile

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull

class LoginFormStateTest {
    @Test
    fun validationPreservesJavaTrimAndExactEndpointInputWithoutReadingOrSavingAnything() {
        val form = LoginFormState()
        assertNull(form.request())
        assertEquals("Factory-Adresse eingeben", form.endpointError)
        form.editEndpoint(TextFieldValue(" https://factory.example/ \t"))
        assertNull(form.request())
        assertEquals("Zugangsschlüssel eingeben", form.secretError)
        form.editSecret(TextFieldValue(" \tsecret\u00a0 \n"))
        val request = requireNotNull(form.request())
        assertEquals(" https://factory.example/ \t", request.endpoint)
        assertEquals("secret\u00a0", request.secret)
        assertFalse(request.toString().contains("secret\u00a0"))
        assertNull(form.endpointError)
        assertNull(form.secretError)
    }

    @Test
    fun synchronousLastEditAndSelectionAreCanonicalAndRecreatedFormsContainNoSecret() {
        val form = LoginFormState("https://factory.example")
        val edit = TextFieldValue("updated-key", selection = TextRange(4))
        form.editSecret(edit)
        form.notice = LoginNotice("Wiederholung geplant", LoginNoticeKind.WAITING)
        assertEquals("updated-key", requireNotNull(form.request()).secret)
        assertEquals(TextRange(4), form.secret.selection)
        form.active = true
        val replacement = LoginFormState(form.endpoint.text)
        assertEquals("", replacement.secret.text)
        assertFalse(replacement.active)
        assertEquals(LoginNoticeKind.NONE, replacement.notice.kind)
        assertEquals("", replacement.notice.text)
        assertNull(replacement.request())
        assertEquals("Zugangsschlüssel eingeben", replacement.secretError)
    }

    @Test
    fun activeAttemptCannotBeResubmittedOrOverwrittenAndErrorsClearOnExplicitEdit() {
        val form = LoginFormState("https://factory.example")
        form.editSecret(TextFieldValue("original-key"))
        form.invalidEndpoint()
        assertEquals("Gültige Factory-Adresse eingeben.", form.endpointError)
        form.editEndpoint(TextFieldValue("https://second.example"))
        assertNull(form.endpointError)
        form.active = true
        form.editEndpoint(TextFieldValue("https://ignored.example"))
        form.editSecret(TextFieldValue("ignored-key"))
        assertNull(form.request())
        assertEquals("https://second.example", form.endpoint.text)
        assertEquals("original-key", form.secret.text)
        form.active = false
        assertEquals("original-key", requireNotNull(form.request()).secret)
    }
}
