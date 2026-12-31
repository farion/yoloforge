package dev.yoloforge.mobile

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

class ProjectLogoTest {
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
