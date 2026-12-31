package dev.yoloforge.mobile

import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class FactoryColdStartTest {
    @Test
    fun savedFactoryIsUsedOnEveryFreshLaunchEvenWhenItIsOffline() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val vault = Vault(context)
        val previous = vault.get("credentials")
        val credentials =
            JSONObject().put("base", "http://127.0.0.1:1").put("token", "cold-start-fixture")
        try {
            vault.put("credentials", credentials)
            // Separate launches deliberately pass no saved Bundle or retained ViewModel.
            repeat(2) {
                ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                    scenario.onActivity { activity ->
                        assertTrue(activity.hasScreen)
                        assertEquals("Verbinden", activity.screenTitle)
                        assertEquals(credentials.getString("base"), activity.api().base)
                        assertEquals(
                            credentials.toString(),
                            Vault(context).get("credentials").toString(),
                        )
                    }
                }
            }
        } finally {
            vault.put("credentials", previous)
        }
    }

    @Test
    fun freshLaunchWithoutCredentialsStillShowsOnboarding() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val vault = Vault(context)
        val previous = vault.get("credentials")
        try {
            vault.put("credentials", null)
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    assertTrue(activity.hasScreen)
                    assertEquals("Willkommen bei YoloForge", activity.screenTitle)
                    assertNull(Vault(context).get("credentials"))
                }
            }
        } finally {
            vault.put("credentials", previous)
        }
    }
}
