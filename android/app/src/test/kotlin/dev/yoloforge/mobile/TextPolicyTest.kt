package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TextPolicyTest {
    @Test
    fun kotlinMigrationRetainsJavaWhitespaceAndUnicodeLengthRules() {
        assertTrue(TextPolicy.blank("\u2003"))
        assertFalse(TextPolicy.blank("\u00a0"))
        assertEquals("\u00a0value\u00a0", TextPolicy.strip("\u00a0value\u00a0"))
        assertEquals("\u2003value\u2003", TextPolicy.trim(" \u2003value\u2003 "))
        val choice =
            OpenCodeQuestion.Choice(
                JSONObject().put("type", "string").put("minLength", 1),
                null,
                null,
            )
        choice.text = "\u00a0"
        assertTrue(choice.valid())
        choice.text = "\u2003"
        assertFalse(choice.valid())
        choice.text = "😀"
        choice.schema.put("maxLength", 1)
        assertTrue(choice.valid())
    }

    @Test
    fun unknownTrailingNonBreakingSpaceDoesNotCreateATerminalAction() {
        val action = "Antwort\n\n[Release anlegen](yoloforge://direct/release)"
        assertNotNull(DirectAction.parse(action))
        assertNull(DirectAction.parse("$action\u00a0"))
        assertEquals("$action\u00a0", DirectAction.visible("$action\u00a0", null))
    }
}
