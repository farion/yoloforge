package dev.yoloforge.mobile

import android.content.Context
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class NavigationPersistenceTest {
    @Test
    fun coldStartLoadsDeviceNavigationWithEveryExistingDestination() {
        val first = Robolectric.buildActivity(MainActivity::class.java).get()
        val edit = first.getPreferences(Context.MODE_PRIVATE).edit()
        edit.clear()
        assertTrue(edit.commit())
        val targets =
            listOf(
                NavigationDestination.Home,
                NavigationDestination.Intent("intent"),
                NavigationDestination.Execution("run", "intent"),
                NavigationDestination.Chat("chat"),
                NavigationDestination.Archive("command", 42, 3),
                NavigationDestination.Release("release"),
                NavigationDestination.Editor("draft"),
            )
        for (target in targets) {
            val saved =
                NavigationSnapshot(
                    section = Section.SESSIONS,
                    endpoint = "https://factory.example",
                    project = "project",
                    destination = target,
                    sessionArchive = true,
                    queryJson = """{"closed":true}""",
                    restoreConversation = true,
                    sessionPane = IntentPane.ORCHESTRATOR,
                    sessionIntegrator = true,
                    overviewScroll = listOf(10, 20, 30, 40),
                )
            assertTrue(DevicePreferences.navigation(first, saved))
            val restarted = Robolectric.buildActivity(MainActivity::class.java).get()
            val restored = requireNotNull(DevicePreferences.navigation(restarted))
            assertEquals(saved, restored)
            assertEquals(
                saved,
                AndroidNavigationState.snapshot(AndroidNavigationState.bundle(restored)),
            )
        }
        assertTrue(DevicePreferences.navigation(first, NavigationSnapshot()))
        assertEquals(NavigationDestination.Home, DevicePreferences.navigation(first)?.destination)
    }

    @Test
    fun navigationUsesTheExistingValidatedStoreAndDoesNotContainDraftOrCredentialText() {
        val activity = Robolectric.buildActivity(MainActivity::class.java).get()
        val edit = activity.getPreferences(Context.MODE_PRIVATE).edit()
        edit.clear()
        assertTrue(edit.commit())
        DevicePreferences.mode(activity, IntentSubmitMode.DRAFT_NEXT)
        assertTrue(
            DevicePreferences.navigation(
                activity,
                NavigationSnapshot(destination = NavigationDestination.Editor("draft")),
            )
        )
        val records = requireNotNull(DevicePreferences.read(activity)).all
        DevicePreferencesFormat.validate(records)
        assertEquals(IntentSubmitMode.DRAFT_NEXT.name, records["intent-submit-mode"])
        val navigation = records["navigation"] as String
        assertFalse(navigation.contains("prompt"))
        assertFalse(navigation.contains("credential"))
    }
}
