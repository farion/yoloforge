package dev.yoloforge.mobile

import kotlin.test.*

class ReleaseFormStateTest {

    private fun state(
        fields: List<ReleaseField>,
        selection: Boolean = true,
        preferred: String? = "two",
    ) =
        ReleaseFormState(
            fields,
            listOf(ReleaseRunner("one", "One"), ReleaseRunner("two", "Two")),
            selection,
            preferred,
        )

    @Test
    fun correctingErrorsRetainsRunnerChoiceAndExplicitFalse() {
        val form =
            state(
                listOf(
                    ReleaseField("flag", ReleaseKind.CHECKBOX),
                    ReleaseField("variant", ReleaseKind.CHOICE, options = listOf("a", "b")),
                    ReleaseField("n", ReleaseKind.NUMBER),
                    ReleaseField("t", ReleaseKind.TEXT, required = true),
                )
            )
        form.runnerIndex = 0
        form.checks["flag"] = false
        form.choices["variant"] = "b"
        form.text.getValue("n").edit { replace(0, length, "1e999") }
        assertNull(form.validatedValues())
        assertEquals(mapOf("t" to "Pflichtfeld", "n" to "Ungültiger Wert"), form.errors.toMap())
        form.text.getValue("n").edit { replace(0, length, "+42") }
        form.text.getValue("t").edit { replace(0, length, "  Eingabe ") }
        val values = requireNotNull(form.validatedValues())
        assertEquals("one", form.runnerId())
        assertEquals(false, values.getValue("flag"))
        assertEquals("b", values.getValue("variant"))
        assertEquals(42L, values.getValue("n"))
        assertEquals("  Eingabe ", values.getValue("t"))
        assertTrue(form.errors.isEmpty())
    }

    @Test
    fun defaultsAndOptionalTriStateKeepTheExistingProtocolTypes() {
        val form =
            state(
                listOf(
                    ReleaseField("required", ReleaseKind.CHECKBOX, required = true),
                    ReleaseField("optional", ReleaseKind.CHECKBOX),
                    ReleaseField("set", ReleaseKind.CHECKBOX, defaultChecked = false),
                    ReleaseField(
                        "choice",
                        ReleaseKind.CHOICE,
                        options = listOf("a", "b"),
                        defaultText = "b",
                    ),
                    ReleaseField("number", ReleaseKind.NUMBER, defaultText = "4"),
                )
            )
        val values = requireNotNull(form.validatedValues())
        assertEquals(false, values.getValue("required"))
        assertNull(values.getValue("optional"))
        assertEquals(false, values.getValue("set"))
        assertEquals("b", values.getValue("choice"))
        assertEquals(4L, values.getValue("number"))
        form.checks["optional"] = false
        assertEquals(false, requireNotNull(form.validatedValues()).getValue("optional"))
        assertEquals("two", form.runnerId())
    }

    @Test
    fun lastTextEditIsCanonicalAndInvalidSubmissionKeepsEveryInput() {
        val form =
            state(
                listOf(
                    ReleaseField("title", ReleaseKind.TEXT, required = true),
                    ReleaseField("amount", ReleaseKind.NUMBER, required = true),
                )
            )
        form.text.getValue("title").edit { replace(0, length, "Letzte Eingabe") }
        form.text.getValue("amount").edit { replace(0, length, "NaN") }
        assertNull(form.validatedValues())
        assertEquals("Ungültiger Wert", form.errors["amount"])
        assertEquals("Letzte Eingabe", form.text.getValue("title").text.toString())
        assertEquals("NaN", form.text.getValue("amount").text.toString())
        form.text.getValue("amount").edit { replace(0, length, "-2.5") }
        val values = requireNotNull(form.validatedValues())
        assertEquals("Letzte Eingabe", values.getValue("title"))
        assertEquals(-2.5, values.getValue("amount"))
        assertTrue(form.errors.isEmpty())
    }

    @Test
    fun validationRejectsOverflowUnsupportedOptionsAndInvalidText() {
        val number = ReleaseField("amount", ReleaseKind.NUMBER)
        assertEquals(Long.MAX_VALUE, number.validate("9223372036854775807"))
        assertEquals(0.25, number.validate(" +2.5e-1 "))
        for (invalid in listOf("9223372036854775808", "Infinity", "0x1p0", "1e999")) {
            assertFailsWith<IllegalArgumentException> { number.validate(invalid) }
        }
        val title = ReleaseField("title", ReleaseKind.TEXT)
        val limit = "ä".repeat(2048)
        assertEquals(limit, title.validate(limit))
        assertFailsWith<IllegalArgumentException> { title.validate(limit + "x") }
        assertFailsWith<IllegalArgumentException> { title.validate("a\u0000b") }
        val choice = ReleaseField("choice", ReleaseKind.CHOICE, options = listOf("a"))
        assertFailsWith<IllegalArgumentException> { choice.validate("b") }
    }

    @Test
    fun missingRequiredChoiceCannotLeakAnUnlistedDefault() {
        val form =
            state(
                listOf(
                    ReleaseField(
                        "choice",
                        ReleaseKind.CHOICE,
                        required = true,
                        options = listOf("a"),
                        defaultText = "unknown",
                    )
                )
            )
        assertNull(form.validatedValues())
        assertEquals("Pflichtfeld", form.errors["choice"])
        form.choices["choice"] = "a"
        assertEquals("a", requireNotNull(form.validatedValues()).getValue("choice"))
    }

    @Test
    fun absentOrDisabledRunnerSelectionPreservesNullAndFallbackRules() {
        assertNull(state(emptyList(), selection = false).runnerId())
        assertEquals("one", state(emptyList(), preferred = "missing").runnerId())
        assertNull(ReleaseFormState(emptyList(), emptyList(), true, null).runnerId())
    }

    @Test
    fun discardGuardTracksEveryInputAndStopsGuardingAfterReverting() {
        val form =
            state(
                listOf(
                    ReleaseField("title", ReleaseKind.TEXT, defaultText = "Original"),
                    ReleaseField("flag", ReleaseKind.CHECKBOX),
                    ReleaseField(
                        "choice",
                        ReleaseKind.CHOICE,
                        options = listOf("a", "b"),
                        defaultText = "a",
                    ),
                )
            )
        assertFalse(form.hasChanges())
        form.text.getValue("title").edit { replace(0, length, "Neu") }
        assertTrue(form.hasChanges())
        form.text.getValue("title").edit { replace(0, length, "Original") }
        assertFalse(form.hasChanges())
        form.checks["flag"] = false
        assertTrue(form.hasChanges())
        form.checks["flag"] = null
        assertFalse(form.hasChanges())
        form.choices["choice"] = "b"
        assertTrue(form.hasChanges())
        form.choices["choice"] = "a"
        assertFalse(form.hasChanges())
        form.runnerIndex = 0
        assertTrue(form.hasChanges())
        form.runnerIndex = 1
        assertFalse(form.hasChanges())
    }

    @Test
    fun validationErrorsAndInactiveRunnerSelectionAreNotUnsavedChanges() {
        val form =
            state(
                listOf(ReleaseField("title", ReleaseKind.TEXT, required = true)),
                selection = false,
            )
        assertNull(form.validatedValues())
        assertFalse(form.hasChanges())
        form.runnerIndex = 0
        assertFalse(form.hasChanges())
    }
}
