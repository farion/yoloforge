package dev.yoloforge.mobile

import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class CommonHeaderComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun intentCreationIsTheRightmostHeaderActionAndOnlyRunsOnClick() {
        lateinit var header: ActivityHeader
        var creates = 0
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ActivityHeader(context).apply {
                        header = this
                        bind(
                            "Intents",
                            false,
                            ActivityHeaderActions.forScreen("Intents", true, true, false),
                            null,
                            object : ActivityHeader.Actions {
                                override fun navigation() = Unit

                                override fun createChat() = Unit

                                override fun createIntent() {
                                    creates++
                                }

                                override fun refresh() = Unit
                            },
                        )
                    }
                }
            )
        }
        compose.runOnIdle {
            val actions =
                (0 until header.childCount)
                    .map { header.getChildAt(it) }
                    .filterIsInstance<NavigationActionView>()
            assertEquals(0, creates)
            assertEquals("Neuer Intent", actions.last().label)
            assertTrue(actions.last().left > actions.single { it.label == "Aktualisieren" }.left)
            assertEquals(1, actions.count { it.icon == R.drawable.ic_plus })
        }
        compose.onNodeWithContentDescription("Neuer Intent").performClick()
        compose.runOnIdle { assertEquals(1, creates) }
    }

    @Test
    fun headingIsAccessibleLiteralTextAndActionsRunOnlyOnExplicitClick() {
        lateinit var header: ActivityHeader
        var navigations = 0
        var creates = 0
        var refreshes = 0
        compose.setContent {
            AndroidView(
                factory = { context ->
                    ActivityHeader(context).apply {
                        header = this
                        bind(
                            "Chats",
                            false,
                            ActivityHeaderActions(true, true, true),
                            null,
                            object : ActivityHeader.Actions {
                                override fun navigation() {
                                    navigations++
                                }

                                override fun createChat() {
                                    creates++
                                }

                                override fun createIntent() = Unit

                                override fun refresh() {
                                    refreshes++
                                }
                            },
                        )
                        heading.show("**Ungekürzter Originaltitel**")
                    }
                }
            )
        }
        compose
            .onNodeWithText("**Ungekürzter Originaltitel**", useUnmergedTree = true)
            .assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading))
        compose.runOnIdle {
            assertEquals(0, navigations + creates + refreshes)
            val actions =
                (0 until header.childCount)
                    .map { header.getChildAt(it) }
                    .filterIsInstance<NavigationActionView>()
            assertEquals("Neuer Chat", actions.last().label)
            assertEquals(R.drawable.ic_chat_circle_text, actions.last().icon)
            assertFalse(actions.any { it.icon == R.drawable.ic_plus })
        }
        compose.onNodeWithContentDescription("Neuer Chat").performClick()
        compose.onNodeWithContentDescription("Aktualisieren").performClick()
        compose.onNodeWithContentDescription("Navigation öffnen").performClick()
        compose.runOnIdle {
            assertEquals(1, navigations)
            assertEquals(1, creates)
            assertEquals(1, refreshes)
        }
    }

    @Test
    fun loadingBlocksComposedHeaderActionsExceptBackAndDoesNotEraseBusinessBlockers() {
        lateinit var frame: FrameLayout
        lateinit var surface: LinearLayout
        lateinit var header: ActivityHeader
        lateinit var overlay: PageLoadingOverlay
        var backs = 0
        var refreshes = 0
        compose.setContent {
            AndroidView(
                factory = { context ->
                    FrameLayout(context).also { root ->
                        frame = root
                        surface =
                            LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
                        header =
                            ActivityHeader(context).apply {
                                bind(
                                    "Chats",
                                    false,
                                    ActivityHeaderActions(true, true, true),
                                    { backs++ },
                                    object : ActivityHeader.Actions {
                                        override fun navigation() = Unit

                                        override fun createChat() = Unit

                                        override fun createIntent() = Unit

                                        override fun refresh() {
                                            refreshes++
                                        }
                                    },
                                )
                            }
                        surface.addView(
                            header,
                            LinearLayout.LayoutParams(-1, FactoryStyle.dp(context, 54)),
                        )
                        root.addView(surface, FrameLayout.LayoutParams(-1, -1))
                    }
                }
            )
        }
        compose.runOnIdle {
            overlay =
                PageLoadingOverlay(frame, surface, header, header.back).also {
                    it.reason("Headerdaten werden geladen.")
                }
        }
        compose.onNodeWithContentDescription("Aktualisieren").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Neuer Chat").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Zurück").assertIsEnabled().performClick()
        compose.runOnIdle {
            val action =
                (0 until header.childCount)
                    .map { header.getChildAt(it) }
                    .filterIsInstance<NavigationActionView>()
                    .single { it.label == "Aktualisieren" }
            action.blocked = "Kein Projekt ausgewählt"
            overlay.dismiss()
            assertEquals(1, backs)
            assertEquals(0, refreshes)
        }
        compose.onNodeWithContentDescription("Aktualisieren").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Neuer Chat").assertIsEnabled()
    }
}
