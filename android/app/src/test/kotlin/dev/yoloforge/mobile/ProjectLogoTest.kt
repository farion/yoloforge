package dev.yoloforge.mobile

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

class ProjectLogoTest {
    @Test
    fun initialUsesTrimmedProjectNameAndUnicodeUppercase() {
        assertEquals("N", projectInitial("  No Cause For Alarm"))
        assertEquals("Ä", projectInitial("äpfel"))
        assertEquals("SS", projectInitial("ßeta"))
        assertEquals("𐐀", projectInitial("𐐨 project"))
        assertEquals("?", projectInitial(" \t"))
    }

    @Test
    fun initialDoesNotDependOnDeviceLanguage() {
        val previous = Locale.getDefault()
        try {
            Locale.setDefault(Locale.forLanguageTag("tr"))
            assertEquals("I", projectInitial("identity"))
        } finally {
            Locale.setDefault(previous)
        }
    }
}
