package dev.yoloforge.mobile

/**
 * 0.2.142+ Activity preferences: the bridge adds only a marker, never drops values. Remove this
 * importer explicitly after the bridge support window, not by a clock.
 */
internal object BridgeDevicePreferences {
    fun validate(records: Map<String, *>) {
        require(!records.containsKey(DevicePreferencesFormat.MARKER)) {
            "Device settings already versioned"
        }
        DevicePreferencesFormat.validateValues(records)
    }
}
