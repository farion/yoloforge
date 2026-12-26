package dev.yoloforge.mobile

import android.content.Context
import android.content.SharedPreferences

/** Uses Android's existing preference store and atomic commit, not a second storage adapter. */
internal object DevicePreferences {
    private val validated = java.util.WeakHashMap<SharedPreferences, Map<String, *>>()

    private fun open(activity: MainActivity): SharedPreferences = synchronized(this) {
        val preferences = activity.getPreferences(Context.MODE_PRIVATE)
        val records = preferences.all
        if (validated[preferences] != records) {
            if (records.containsKey(DevicePreferencesFormat.MARKER)) {
                DevicePreferencesFormat.validate(records)
            } else {
                if (records.isNotEmpty()) BridgeDevicePreferences.validate(records)
                check(preferences.edit().putString(DevicePreferencesFormat.MARKER, DevicePreferencesFormat.marker()).commit()) {
                    "Lokale Einstellungen konnten nicht gespeichert werden"
                }
            }
            validated[preferences] = preferences.all
        }
        preferences
    }

    fun read(activity: MainActivity): SharedPreferences? = try {
        open(activity)
    } catch (failure: Exception) {
        activity.toast(failure.message ?: "Lokale Einstellungen nicht lesbar")
        null
    }

    fun mode(activity: MainActivity, mode: IntentSubmitMode) {
        write(activity) { putString("intent-submit-mode", mode.name) }
    }

    fun confirm(activity: MainActivity, action: String): Boolean {
        if (!action.startsWith("direct-action/")) {
            activity.toast("Ungültige lokale Aktionsbestätigung")
            return false
        }
        return write(activity) { putBoolean(action, true) }
    }

    private fun write(activity: MainActivity, edit: SharedPreferences.Editor.() -> Unit): Boolean = try {
        synchronized(this) {
            check(open(activity).edit().apply(edit).commit()) { "Lokale Einstellungen konnten nicht gespeichert werden" }
        }
        true
    } catch (failure: Exception) {
        activity.toast(failure.message ?: "Lokale Einstellungen konnten nicht gespeichert werden")
        false
    }
}
