package dev.yoloforge.mobile

import kotlin.test.*

class TextPolicyTest {
    @Test
    fun preservesNonBreakingSpacesAndDistinguishesStripFromAsciiTrim() {
        assertTrue(TextPolicy.blank("\u2003"))
        for (space in listOf('\u00a0', '\u2007', '\u202f', '\u0085')) {
            assertFalse(TextPolicy.blank("$space"))
            assertEquals("${space}value$space", TextPolicy.strip("\t${space}value$space\n"))
        }
        assertTrue(TextPolicy.blank("\u001c\u001f\t\n\u2028\u2029"))
        assertEquals(" value", TextPolicy.stripTrailing(" value\u2003\t"))
        assertEquals("\u2003value\u2003", TextPolicy.trim(" \u2003value\u2003 "))
    }
}
