package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.material3.Text
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class OutputDialogComposeTest {
    @get:Rule val compose = createComposeRule()

    private fun context(): Context {
        lateinit var context: Context
        compose.setContent {
            context = LocalContext.current
            Text("Existing screen")
        }
        return compose.runOnIdle { context }
    }

    @Test
    fun unknownFilesUseACompactActionDialogWithoutATextOrSizeError() {
        val context = context()
        var saved = 0
        var shared = 0
        lateinit var dialog: FilePreviewDialog
        compose.runOnIdle {
            dialog =
                FilePreviewDialog(
                    context,
                    "assets/archive.zip",
                    { true },
                    { fail("Unexpected failure") },
                    { saved++ },
                    { shared++ },
                )
            dialog.show()
            dialog.load {
                JSONObject()
                    .put("status", "file")
                    .put("name", "archive.zip")
                    .put("bytes", 8_000_000)
            }
        }
        try {
            compose.waitUntil(5_000) {
                compose
                    .onAllNodesWithText(context.getString(R.string.preview_save))
                    .fetchSemanticsNodes()
                    .isNotEmpty()
            }
            compose.onNodeWithText(context.getString(R.string.preview_save)).performClick()
            compose.onNodeWithText(context.getString(R.string.preview_share)).performClick()
            compose.onAllNodesWithText("256 KiB", substring = true).fetchSemanticsNodes().let {
                assertTrue(it.isEmpty())
            }
            compose.runOnIdle {
                assertEquals(1, saved)
                assertEquals(1, shared)
                assertTrue(
                    dialog.window!!.decorView.height <
                        context.resources.displayMetrics.heightPixels / 2
                )
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun confirmationClaimsItsCallbackBeforeAnySecondClick() {
        val context = context()
        var calls = 0
        lateinit var dialog: ConfirmationDialog
        compose.runOnIdle {
            dialog =
                ConfirmationDialog(context, "Intent löschen", "Wirklich?", "Löschen") { calls++ }
            dialog.show()
        }
        try {
            val click =
                compose
                    .onNodeWithText("Löschen")
                    .fetchSemanticsNode()
                    .config[androidx.compose.ui.semantics.SemanticsActions.OnClick]
                    .action!!
            compose.runOnIdle {
                click()
                click()
                assertEquals(1, calls)
            }
            compose.onNodeWithText("Existing screen").assertIsDisplayed()
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun failedProjectDeletionKeepsTheTypedNameAndAllowsAnExplicitRetry() {
        val context = context()
        val attempts = mutableListOf<String>()
        lateinit var dialog: ProjectDeletionDialog
        compose.runOnIdle {
            dialog =
                ProjectDeletionDialog(context, "Project A") {
                    attempts.add(it)
                    attempts.size > 1
                }
            dialog.show()
        }
        try {
            compose.onNodeWithText("Löschen").assertIsNotEnabled()
            compose
                .onNodeWithContentDescription("Vollständiger Projektname")
                .performTextReplacement("Project A ")
            compose.onNodeWithText("Löschen").assertIsNotEnabled()
            compose
                .onNodeWithContentDescription("Vollständiger Projektname")
                .performTextReplacement("Project A")
            compose.onNodeWithText("Löschen").performClick()
            compose.runOnIdle {
                assertTrue(dialog.isShowing)
                assertEquals(listOf("Project A"), attempts)
            }
            compose.onNodeWithText("Löschen").performClick()
            compose.runOnIdle {
                assertFalse(dialog.isShowing)
                assertEquals(listOf("Project A", "Project A"), attempts)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun filePreviewStartsOnlyOnceAndRecompositionNeverReloadsIt() {
        val context = context()
        val reads = AtomicInteger()
        lateinit var dialog: FilePreviewDialog
        compose.runOnIdle {
            dialog =
                FilePreviewDialog(context, "src/test.kt", { true }, { fail("Unexpected failure") })
            dialog.show()
        }
        try {
            compose
                .onNodeWithContentDescription(context.getString(R.string.content_loading))
                .assertIsDisplayed()
            compose.runOnIdle {
                repeat(2) {
                    dialog.load {
                        reads.incrementAndGet()
                        JSONObject().put("status", "text").put("content", "whole output")
                    }
                }
            }
            compose.waitUntil(5000) {
                compose.onAllNodesWithText("whole output").fetchSemanticsNodes().isNotEmpty()
            }
            compose
                .onNodeWithContentDescription(context.getString(R.string.content_loading))
                .assertDoesNotExist()
            compose.onNodeWithText("whole output").assertIsDisplayed()
            compose.onNodeWithText("src/test.kt").assertIsDisplayed()
            compose.runOnIdle { assertEquals(1, reads.get()) }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun dismissCancelsTheOutstandingFileReadWithoutReportingAFailure() {
        val context = context()
        val started = CountDownLatch(1)
        val interrupted = CountDownLatch(1)
        val release = CountDownLatch(1)
        var failures = 0
        lateinit var dialog: FilePreviewDialog
        compose.runOnIdle {
            dialog = FilePreviewDialog(context, "large.txt", { true }, { failures++ })
            dialog.show()
            dialog.load {
                started.countDown()
                try {
                    release.await()
                    JSONObject().put("status", "text").put("content", "late")
                } catch (error: InterruptedException) {
                    interrupted.countDown()
                    throw error
                }
            }
        }
        try {
            assertTrue(started.await(5, TimeUnit.SECONDS))
            compose.runOnIdle { dialog.dismiss() }
            assertTrue(interrupted.await(5, TimeUnit.SECONDS))
            compose.runOnIdle { assertEquals(0, failures) }
        } finally {
            release.countDown()
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun closingTheSubagentPickerRunsItsCancelCallbackButSelectionDoesNot() {
        val context = context()
        var cancels = 0
        var selections = 0
        lateinit var dialog: ChoicePickerDialog
        fun open() =
            compose.runOnIdle {
                dialog =
                    ChoicePickerDialog(
                        context,
                        "Subagents",
                        listOf("main", "child"),
                        -1,
                        true,
                        null,
                        { selections++ },
                        "Schließen",
                    )
                dialog.setOnCancelListener { cancels++ }
                dialog.show()
            }
        open()
        try {
            compose.onNodeWithText("Schließen").performClick()
            compose.runOnIdle {
                assertEquals(1, cancels)
                assertEquals(0, selections)
            }
            open()
            compose.onNodeWithText("child").performClick()
            compose.runOnIdle {
                assertEquals(1, cancels)
                assertEquals(1, selections)
            }
        } finally {
            compose.runOnIdle { dialog.dismiss() }
        }
    }

    @Test
    fun headerActionsAlwaysPrecedeTheOverflowAnchor() {
        val context = context()
        compose.runOnIdle {
            val header = LinearLayout(context)
            val menu = TextView(context)
            val first = TextView(context)
            val second = TextView(context)
            HeaderNavigation.addAction(header, menu, true)
            HeaderNavigation.addAction(header, first, false)
            HeaderNavigation.addAction(header, second, false)
            assertSame(first, header.getChildAt(0))
            assertSame(second, header.getChildAt(1))
            assertSame(menu, header.getChildAt(2))
            assertEquals(FactoryStyle.dp(context, 46), menu.layoutParams.width)
        }
    }
}
