package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class FormStateTest {
    @Test
    fun typedConditionsFilterAnswersWithoutErasingDraftsOrHiddenMetadata() {
        val count = FormFieldUi("count", "integer", 3)
        val conditional =
            FormFieldUi(
                "conditional",
                "string",
                required = true,
                conditions = listOf(FormCondition("count", "eq", 9)),
            )
        val retained =
            FormFieldUi(
                "retained",
                "string",
                "kept",
                conditions = listOf(FormCondition("count", "neq", 9)),
            )
        val metadata = FormFieldUi("metadata", "string", "server-owned", hidden = true)
        val form = FormState(count, conditional, retained, metadata)
        assertFalse(form.visible(conditional))
        assertFalse(form.visible(metadata))
        assertFalse("conditional" in form.answer())
        assertEquals("server-owned", form.answer()["metadata"])
        count.text = "9"
        assertTrue(form.visible(conditional))
        assertFalse(form.visible(retained))
        assertEquals("kept", retained.draft())
        failure("Pflichtfeld fehlt: conditional") { form.answer() }
        conditional.text = "ready"
        assertFalse("retained" in form.answer())
        assertEquals("ready", form.answer()["conditional"])
    }

    @Test
    fun multiselectPreservesOptionOrderAndDeduplicatesCustomNewlineValues() {
        val field =
            FormFieldUi(
                "features",
                "multiselect",
                listOf("mouse", "own"),
                custom = true,
                options = listOf(FormOptionUi("mouse"), FormOptionUi("mouse"), FormOptionUi("keys")),
            )
        assertEquals(setOf(0), field.selected)
        assertEquals("own", field.text)
        field.select(2)
        field.select(1)
        field.text = "own\r\nmouse\nsecond\nown\n"
        assertEquals(listOf("mouse", "keys", "own", "second"), field.answer())
        assertEquals(field.answer(), field.draft())
    }

    @Test
    fun suggestionsChangeOnlyTheRawFieldAndDoNotCoerceStringAnswers() {
        val field =
            FormFieldUi(
                "name",
                "string",
                custom = true,
                options = listOf(FormOptionUi(42, "Answer", "Details")),
            )
        assertEquals("Answer — Details", field.options.single().label)
        field.select(0)
        assertEquals("42", field.answer())
    }

    @Test
    fun numericAnswersRequireAsciiDigitsIncludingTheExponent() {
        val number = FormFieldUi("number", "number", "1e+2")
        val integer = FormFieldUi("integer", "integer", "-42")
        assertEquals(100.0, number.answer())
        assertEquals(-42L, integer.answer())
        for (invalid in listOf("1e٠", "1E-٢", "١.5")) {
            number.text = invalid
            failure("number: gueltigen Wert eingeben") { number.answer() }
        }
        integer.text = "٤٢"
        failure("integer: gueltigen Wert eingeben") { integer.answer() }
    }

    @Test
    fun validationKeepsUnicodeCodePointLengthNumericBoundsAndSelectionLimits() {
        val name = FormFieldUi("name", "string", "😀", length = 1..1)
        val number = FormFieldUi("number", "number", "1.25", minimum = -2.0, maximum = 2.0)
        val choices = FormFieldUi("choices", "multiselect", required = true, maxItems = 1)
        choices.text = "one"
        val form = FormState(name, number, choices)
        assertEquals("😀", form.answer()["name"])
        number.text = "Infinity"
        failure("number: gueltigen Wert eingeben") { form.answer() }
        number.text = "3"
        failure("Zahl ausserhalb des Bereichs: number") { form.answer() }
        number.text = "0"
        choices.text = "one\ntwo"
        failure("Anzahl der Auswahlwerte ungueltig: choices") { form.answer() }
        choices.text = "one"
        name.text = "😀x"
        failure("Textlaenge ungueltig: name") { form.answer() }
    }

    @Test
    fun malformedAndUnsupportedSchemaNeverProducesAPartiallyUsableForm() {
        failure("Doppelter Feldschluessel") {
            FormState(FormFieldUi("a", "string"), FormFieldUi("a", "number"))
        }
        failure("Feldtyp object bitte in OpenCode beantworten") { FormFieldUi("a", "object") }
        failure("Unbekannte Formularbedingung") { FormCondition("b", "gt", 1) }
        failure("Zu viele Formularfelder") {
            FormState(65) { error("must reject before decoding") }
        }
    }

    private fun failure(message: String, operation: () -> Unit) {
        assertEquals(message, assertFailsWith<IllegalArgumentException>(block = operation).message)
    }
}
