package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class DevicePreferencesFormatTest {
    @Test
    fun bridgePreservesModeAndHistoricalConfirmedActionsWithoutReplayingThem() {
        val original =
            mapOf<String, Any>(
                "intent-submit-mode" to "DRAFT_NEXT",
                "direct-action/https://factory.example/chat/message" to true,
            )
        BridgeDevicePreferences.validate(original)
        val current =
            original + (DevicePreferencesFormat.MARKER to DevicePreferencesFormat.marker())
        DevicePreferencesFormat.validate(current)
        assertEquals(original, current - DevicePreferencesFormat.MARKER)
    }

    @Test
    fun futureVersionsUnknownSettingsAndInvalidValuesRefuseMigrationOrWrites() {
        val future =
            mapOf(
                DevicePreferencesFormat.MARKER to
                    """{"format":"yoloforge-device-settings","version":2}"""
            )
        assertThrows(IllegalArgumentException::class.java) {
            DevicePreferencesFormat.validate(future)
        }
        for (invalid in
            listOf(
                mapOf("future-history" to "preserve"),
                mapOf("intent-submit-mode" to "future-mode"),
                mapOf("direct-action/factory/chat/message" to "true"),
            )) {
            val original = invalid.toMap()
            assertThrows(IllegalArgumentException::class.java) {
                BridgeDevicePreferences.validate(invalid)
            }
            assertEquals(original, invalid)
        }
    }
}
