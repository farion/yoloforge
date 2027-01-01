package dev.yoloforge.mobile

import android.content.Context
import android.content.res.Configuration
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.core.content.edit
import java.util.Locale

internal object LocalAppLanguage {
    private const val PREFERENCES = "app-language"

    fun read(context: Context): AppLanguage {
        val tag =
            context
                .getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
                .getString("language", "")
        return AppLanguage.entries.find { it.tag == tag } ?: AppLanguage.Auto
    }

    fun context(base: Context): Context {
        val system = android.content.res.Resources.getSystem().configuration.locales[0].language
        val language = read(base).resolved(system)
        val configuration = Configuration(base.resources.configuration)
        configuration.setLocale(Locale.forLanguageTag(language))
        return base.createConfigurationContext(configuration)
    }

    fun save(context: Context, language: AppLanguage) {
        context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE).edit {
            putString("language", language.tag)
        }
    }
}

@Composable
internal fun MainActivity.AdministrationLanguage(model: AdministrationViewModel) {
    val saved = LocalAppLanguage.read(this)
    val draft = model.languageDraft ?: saved
    LanguageSettings(
        saved,
        draft,
        { model.editLanguage(saved, it) },
        {
            LocalAppLanguage.save(this, draft)
            model.languageDraft = null
            recreate()
        },
    )
}

/** Reuses the same language form without requiring any Factory connection. */
internal fun MainActivity.localLanguageSettings() {
    val model = administration
    model.enter(null)
    model.section = AdministrationSection.Language
    model.current = null
    val close = {
        model.navigate {
            model.active = false
            appSettings()
        }
    }
    screen(
        getString(R.string.administration_language),
        false,
        close,
        null,
        administrationRoute = true,
    )
    settingsPage = SettingsPage.LANGUAGE
    val content = collectionContent {
        if (model.leaving) {
            SettingsConfirmation(
                "Einstellungen verlassen?",
                "Ungespeicherte Eingaben bleiben auf diesem Gerät im Arbeitsspeicher erhalten. Beim Trennen der Factory werden sie entfernt.",
                { model.leaving = false },
                model::confirmNavigation,
            )
        }
        Column {
            TextButton(close) { SettingsText("Zurück") }
            AdministrationLanguage(model)
        }
    }
    content.layoutParams = android.widget.LinearLayout.LayoutParams(-1, -1)
}
