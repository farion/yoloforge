package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

enum class AppLanguage(val tag: String, val label: String) {
    Auto("", "Auto"),
    English("en", "English"),
    German("de", "Deutsch");

    fun resolved(systemLanguage: String): String =
        if (this == Auto) {
            if (systemLanguage.equals("de", ignoreCase = true)) "de" else "en"
        } else tag
}

@Composable
fun LanguageSettings(
    saved: AppLanguage,
    draft: AppLanguage,
    change: (AppLanguage) -> Unit,
    save: () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            SettingsColumn {
                SettingsHeading("Sprache")
                SettingsChoice("Sprache", draft, AppLanguage.entries, { it.label }, change)
                SettingsText(
                    "Die Sprache wird nur auf diesem Gerät gespeichert. Auto verwendet Deutsch bei deutscher Systemsprache, sonst English."
                )
            }
        }
        SettingsSaveFooter(saved != draft, false, null, save)
    }
}
