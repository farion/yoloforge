package dev.yoloforge.mobile

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AndroidLintRegressionTest {
    @Test
    fun historyActivityViewHasTheAndroidToolsConstructor() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val view =
            IntentHistoryActivityView::class
                .java
                .getConstructor(Context::class.java)
                .newInstance(context)
        assertSame(context, view.context)
    }

    @Test
    fun activitySerializesCredentialReadsAndRequiresLoginBeforeCreatingAClient() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val context =
            object : ContextWrapper(activity) {
                override fun getApplicationContext(): Context = this

                override fun getSharedPreferences(name: String, mode: Int): SharedPreferences {
                    assertTrue(Thread.holdsLock(activity))
                    return super.getSharedPreferences(name, mode)
                }
            }
        activity.vault = Vault(context, "signed-out-client")
        val failure = assertThrows(Exception::class.java) { activity.api() }
        assertEquals("Bitte anmelden", failure.message)
        assertNull(activity.activeApi)
        assertFalse(Thread.holdsLock(activity))
    }

    @Test
    fun devicePreferencesAddTheFormatMarkerWithoutLosingExistingSettings() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val preferences = activity.getPreferences(Context.MODE_PRIVATE)
        val edit = preferences.edit()
        edit.clear()
        edit.putString("intent-submit-mode", IntentSubmitMode.DRAFT_NEXT.name)
        assertTrue(edit.commit())
        val current = requireNotNull(DevicePreferences.read(activity))
        assertEquals(
            DevicePreferencesFormat.marker(),
            current.getString(DevicePreferencesFormat.MARKER, null),
        )
        assertEquals(
            IntentSubmitMode.DRAFT_NEXT.name,
            current.getString("intent-submit-mode", null),
        )
        assertTrue(
            DevicePreferences.confirm(
                activity,
                "direct-action/https://factory.example/chat/message",
            )
        )
        assertTrue(current.getBoolean("direct-action/https://factory.example/chat/message", false))
    }

    @Test
    fun vaultInitializationCommitsSynchronouslyAndRetriesAFailedCommit() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val preferences = context.getSharedPreferences("lint-vault", Context.MODE_PRIVATE)
        val edit = preferences.edit()
        edit.clear()
        assertTrue(edit.commit())
        val tracked = CommitPreferences(preferences)
        val wrapped =
            object : ContextWrapper(context) {
                override fun getApplicationContext(): Context = this

                override fun getSharedPreferences(name: String, mode: Int): SharedPreferences =
                    tracked
            }
        val vault = Vault(wrapped)
        tracked.failCommit = true
        assertThrows(IllegalStateException::class.java) { vault.get("absent") }
        assertEquals(1, tracked.commits)
        assertTrue(preferences.all.isEmpty())

        tracked.failCommit = false
        assertNull(vault.get("absent"))
        assertEquals(2, tracked.commits)
        assertEquals(mapOf(VaultFormat.MARKER to VaultFormat.marker()), preferences.all)
        assertNull(vault.get("absent"))
        assertEquals(2, tracked.commits)
    }

    private class CommitPreferences(private val delegate: SharedPreferences) :
        SharedPreferences by delegate {
        var failCommit = false
        var commits = 0

        override fun edit(): SharedPreferences.Editor {
            val editor = delegate.edit()
            return object : SharedPreferences.Editor by editor {
                override fun clear(): SharedPreferences.Editor {
                    editor.clear()
                    return this
                }

                override fun putString(key: String?, value: String?): SharedPreferences.Editor {
                    editor.putString(key, value)
                    return this
                }

                override fun commit(): Boolean {
                    commits++
                    return !failCommit && editor.commit()
                }

                override fun apply() =
                    throw AssertionError("Vault migration must check synchronous commit failures")
            }
        }
    }
}
