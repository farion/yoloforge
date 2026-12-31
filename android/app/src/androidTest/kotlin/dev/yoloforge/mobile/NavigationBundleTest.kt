package dev.yoloforge.mobile

import android.os.Bundle
import org.junit.Assert.*
import org.junit.Test

class NavigationBundleTest {
    @Test
    fun recreationKeepsFrameworkStateAndNormalizesOnlyAppNavigation() {
        val saved =
            Bundle().apply {
                putString("framework-owned-key", "keep")
                putString("section", "SESSIONS")
                putString("factory", "https://factory.example")
                putString("project", "project")
                putString("openDirect", "chat")
                putBoolean("sessionArchive", true)
                putIntArray("overviewScrollY", intArrayOf(1, 2, 3, 4))
            }
        val restored = AndroidNavigationState.normalize(saved)
        assertEquals("keep", restored.getString("framework-owned-key"))
        assertEquals("SESSIONS", restored.getString("section"))
        assertEquals("project", restored.getString("project"))
        assertEquals("https://factory.example", restored.getString("factory"))
        assertEquals("chat", restored.getString("openDirect"))
        assertTrue(restored.getBoolean("sessionArchive"))
        assertArrayEquals(intArrayOf(1, 2, 3, 4), restored.getIntArray("overviewScrollY"))
        assertEquals("chat", saved.getString("openDirect"))
    }

    @Test
    fun competingLegacyRoutesAreRemovedWithoutWritingCredentialsOrDrafts() {
        val old =
            Bundle().apply {
                putBoolean("connectionDetails", true)
                putString("openDirect", "old-chat")
                putString("openRun", "old-execution")
            }
        val result = AndroidNavigationState.normalize(old)
        assertTrue(result.getBoolean("connectionDetails"))
        assertFalse(result.containsKey("openDirect"))
        assertFalse(result.containsKey("openRun"))
        assertFalse(result.containsKey("credentials"))
        assertFalse(result.containsKey("draft"))
    }
}
