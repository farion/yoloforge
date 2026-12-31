package dev.yoloforge.mobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.app.ActivityOptionsCompat
import androidx.lifecycle.Lifecycle
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ActivityDocumentsTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private class Results : ActivityResultRegistry() {
        var request = -1

        override fun <I, O> onLaunch(
            requestCode: Int,
            contract: ActivityResultContract<I, O>,
            input: I,
            options: ActivityOptionsCompat?,
        ) {
            request = requestCode
        }

        fun deliver(code: Int, uri: Uri?) {
            dispatchResult(request, code, uri?.let { Intent().setData(it) })
        }
    }

    private class Host : ActivityDocuments.Host {
        var compose = false
        val accepted = ArrayList<Uri>()
        var cancelledExports = 0

        override fun composing() = compose

        override fun currentEditor(editor: SessionEditor) = false

        override fun intentAttachment(uri: Uri) {
            accepted.add(uri)
        }

        override fun archiveExport(uri: Uri) {
            accepted.add(uri)
        }

        override fun cancelArchiveExport() {
            cancelledExports++
        }

        override fun feedback(message: String) = fail(message)

        override fun error(message: String?) = fail(message)
    }

    @Test
    fun intentSelectionIsConsumedOnceOrDeliveredToTheAlreadyActiveEditor() {
        val scenario = compose.activityRule.scenario
        val registry = Results()
        val host = Host()
        lateinit var documents: ActivityDocuments
        scenario.moveToState(Lifecycle.State.CREATED)
        scenario.onActivity { documents = ActivityDocuments(it, host, registry) }
        scenario.moveToState(Lifecycle.State.RESUMED)
        scenario.onActivity {
            val uri = Uri.parse("content://test/image")
            documents.launch(
                Intent(Intent.ACTION_OPEN_DOCUMENT),
                ActivityDocuments.INTENT_ATTACHMENT,
            )
            registry.deliver(Activity.RESULT_OK, uri)
            assertTrue(host.accepted.isEmpty())
            assertEquals(uri, documents.takeIntentAttachment())
            assertNull(documents.takeIntentAttachment())
            host.compose = true
            documents.launch(
                Intent(Intent.ACTION_OPEN_DOCUMENT),
                ActivityDocuments.INTENT_ATTACHMENT,
            )
            registry.deliver(Activity.RESULT_OK, uri)
            assertEquals(listOf(uri), host.accepted)
            assertNull(documents.takeIntentAttachment())
        }
    }

    @Test
    fun screenChangeDropsTheOldQuestionCallbackAndArchiveCancellationClearsItsPendingExport() {
        val scenario = compose.activityRule.scenario
        val registry = Results()
        val host = Host()
        lateinit var documents: ActivityDocuments
        scenario.moveToState(Lifecycle.State.CREATED)
        scenario.onActivity { documents = ActivityDocuments(it, host, registry) }
        scenario.moveToState(Lifecycle.State.RESUMED)
        scenario.onActivity {
            var accepted = 0
            documents.pickQuestionImage { accepted++ }
            documents.clearScreenTargets()
            registry.deliver(Activity.RESULT_OK, Uri.parse("content://test/image"))
            assertEquals(0, accepted)
            documents.launch(
                Intent(Intent.ACTION_CREATE_DOCUMENT),
                ActivityDocuments.ARCHIVE_EXPORT,
            )
            registry.deliver(Activity.RESULT_CANCELED, null)
            assertEquals(1, host.cancelledExports)
        }
    }
}
