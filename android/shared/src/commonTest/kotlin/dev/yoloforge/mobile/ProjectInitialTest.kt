package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class ProjectInitialTest {
    @Test
    fun initialUsesTrimmedProjectNameAndUnicodeUppercase() {
        assertEquals("N", projectInitial("  No Cause For Alarm"))
        assertEquals("Ä", projectInitial("äpfel"))
        assertEquals("SS", projectInitial("ßeta"))
        assertEquals("𐐀", projectInitial("𐐨 project"))
        assertEquals("?", projectInitial(" \t"))
    }
}
