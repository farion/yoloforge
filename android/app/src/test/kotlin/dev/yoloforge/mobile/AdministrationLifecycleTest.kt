package dev.yoloforge.mobile

import android.content.res.Configuration
import androidx.activity.ComponentActivity
import androidx.core.content.edit
import androidx.lifecycle.ViewModelProvider
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AdministrationLifecycleTest {
    @Test
    fun offlineLanguageRouteRestoresAcrossRecreationWithoutAFactoryClient() {
        val controller = Robolectric.buildActivity(MainActivity::class.java).setup()
        try {
            val activity = controller.get()
            activity.localLanguageSettings()
            val model = activity.administration
            assertNull(model.client)
            model.editLanguage(AppLanguage.Auto, AppLanguage.German)
            controller.configurationChange(
                Configuration(activity.resources.configuration).apply {
                    orientation = Configuration.ORIENTATION_LANDSCAPE
                }
            )
            val restored = controller.get()
            assertNotSame(activity, restored)
            assertSame(model, restored.administration)
            assertEquals(SettingsPage.LANGUAGE, restored.settingsPage)
            assertEquals(AppLanguage.German, model.languageDraft)
            assertNull(model.client)
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun activityRecreationRetainsNavigationAndSecretDraftOnlyInItsViewModel() {
        val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
        try {
            val activity = controller.get()
            val model = ViewModelProvider(activity)[AdministrationViewModel::class.java]
            model.enter(null)
            model.section = AdministrationSection.Providers
            val editor = model.editor
            editor.open("Provider", "one", JsonObject(emptyMap()))
            editor.edit("key", JsonPrimitive("memory-only-secret"))
            model.editLanguage(AppLanguage.Auto, AppLanguage.German)
            controller.configurationChange(
                Configuration(activity.resources.configuration).apply {
                    orientation = Configuration.ORIENTATION_LANDSCAPE
                }
            )
            assertNotSame(activity, controller.get())
            val restored = ViewModelProvider(controller.get())[AdministrationViewModel::class.java]
            assertSame(model, restored)
            assertTrue(restored.active)
            assertEquals(AdministrationSection.Providers, restored.section)
            assertSame(editor, restored.editor)
            assertEquals("memory-only-secret", restored.editor.draft.settingsText("key"))
            assertEquals(AppLanguage.German, restored.languageDraft)
            restored.clear()
            assertNull(editor.title)
            assertTrue(editor.draft.isEmpty())
        } finally {
            controller.pause().stop().destroy()
        }
    }

    @Test
    fun localLanguageIsSavedPerDeviceAndChangesTheConfigurationContext() {
        val application = RuntimeEnvironment.getApplication()
        try {
            LocalAppLanguage.save(application, AppLanguage.German)
            assertEquals(AppLanguage.German, LocalAppLanguage.read(application))
            assertEquals(
                "de",
                LocalAppLanguage.context(application).resources.configuration.locales[0].language,
            )
            LocalAppLanguage.save(application, AppLanguage.English)
            assertEquals(AppLanguage.English, LocalAppLanguage.read(application))
            assertEquals(
                "en",
                LocalAppLanguage.context(application).resources.configuration.locales[0].language,
            )
            LocalAppLanguage.save(application, AppLanguage.Auto)
            assertEquals(AppLanguage.Auto, LocalAppLanguage.read(application))
        } finally {
            application.getSharedPreferences("app-language", 0).edit(commit = true) { clear() }
        }
    }
}
