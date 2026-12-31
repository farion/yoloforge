package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ProviderUsageProjectionTest {
    private fun data() =
        JSONObject()
            .put("name", "Testzugang")
            .put("access_id", "factory-openai-example")
            .put("provider_id", "openai")
            .put(
                "windows",
                JSONArray()
                    .put(
                        JSONObject()
                            .put("remaining_percent", 25)
                            .put("duration_seconds", 3600)
                            .put("resets_unix_ms", 3_600_000)
                    ),
            )

    @Test
    fun composedUsageReceivesAnImmutableSnapshotRatherThanMutableJsonOrAClock() {
        val source = data()
        val state = ProviderUsageView.project(source, true, null, 1_800_000)
        assertEquals(25.0, state.remaining!!, 0.0)
        assertEquals(0.5, state.timeRemaining!!, 0.0)
        assertEquals("30m", state.countdown)
        assertEquals("OpenAI (ChatGPT)", state.caption)
        source
            .put("name", "changed")
            .getJSONArray("windows")
            .getJSONObject(0)
            .put("remaining_percent", 99)
        assertEquals("Testzugang", state.name)
        assertEquals(25.0, state.remaining, 0.0)
        assertEquals("Testzugang", state.info.title)
    }

    @Test
    fun offlineUsageNeverInventsAQuotaOrResetAndIncludesTheConcreteReadError() {
        val state = ProviderUsageView.project(data(), false, "HTTP 503", 1_800_000)
        assertEquals("—", state.percent)
        assertNull(state.remaining)
        assertNull(state.timeRemaining)
        assertNull(state.countdown)
        assertTrue(state.info.plainText().contains("Keine Verbindung zur Factory."))
        assertTrue(state.info.plainText().contains("HTTP 503"))
    }

    @Test
    fun structuredTooltipSnapshotsRemainValueComparableAndCannotAliasMutableLists() {
        val resources = arrayListOf("CPU 1 %")
        val sections = arrayListOf(InfoTooltip.Section("Fehler", "konkret"))
        val component = InfoTooltip.Component("Online", FactoryStyle.GREEN, "", resources, "", "")
        val info = InfoTooltip("Runner", "v1", sections, component)
        resources.clear()
        sections.clear()
        val same =
            InfoTooltip(
                "Runner",
                "v1",
                listOf(InfoTooltip.Section("Fehler", "konkret")),
                InfoTooltip.Component("Online", FactoryStyle.GREEN, "", listOf("CPU 1 %"), "", ""),
            )
        assertEquals(same, info)
        assertEquals(same.hashCode(), info.hashCode())
        assertTrue(info.plainText().contains("CPU 1 %"))
        assertThrows(UnsupportedOperationException::class.java) {
            (info.sections as MutableList<*>).clear()
        }
        assertThrows(UnsupportedOperationException::class.java) {
            (component.resources as MutableList<*>).clear()
        }
    }
}
