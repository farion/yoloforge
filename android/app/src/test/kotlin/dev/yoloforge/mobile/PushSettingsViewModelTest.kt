package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class PushSettingsViewModelTest {
    @Test
    fun revisitingAFactoryKeepsTheLatestUnsavedTopicWithoutOverwritingItFromStorage() {
        val model = PushSettingsViewModel()
        val draft = model.draft("https://first.example", "https://ntfy.example/saved")
        draft.edit { replace(0, length, "https://ntfy.example/newest") }
        assertSame(draft, model.draft("https://first.example", "https://ntfy.example/older"))
        assertEquals("https://ntfy.example/newest", draft.text.toString())
    }

    @Test
    fun factorySwitchesCannotReuseAnotherFactorysTopicDraft() {
        val model = PushSettingsViewModel()
        val first = model.draft("https://first.example", "first")
        val second = model.draft("https://second.example", "second")
        first.edit { replace(0, length, "edited-first") }
        assertNotSame(first, second)
        assertEquals("second", second.text.toString())
        assertEquals("edited-first", model.draft("https://first.example", "").text.toString())
    }
}
