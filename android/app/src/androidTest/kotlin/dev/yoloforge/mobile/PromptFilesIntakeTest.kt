package dev.yoloforge.mobile

import android.content.ContentProvider
import android.content.ContentResolver
import android.content.ContentValues
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.util.Base64
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
@SdkSuppress(minSdkVersion = 29) // ContentResolver.wrap is only a test-provider boundary.
class PromptFilesIntakeTest {
    private class Document(private val file: File, var name: String?) : ContentProvider() {
        var queries = 0
        var opens = 0

        override fun onCreate() = true

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): MatrixCursor {
            queries++
            return MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply {
                addRow(arrayOf(name))
            }
        }

        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            opens++
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        }

        override fun getType(uri: Uri) = "application/octet-stream"

        override fun insert(uri: Uri, values: ContentValues?): Uri? = null

        override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            selectionArgs: Array<out String>?,
        ) = 0
    }

    @Test
    fun intakePreservesBytesMimeAndNameWithoutMutatingTheExistingDraft() {
        val file =
            File.createTempFile(
                "prompt-intake-",
                ".bin",
                InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            )
        try {
            val bytes = byteArrayOf(0, -1, 2, 10)
            file.writeBytes(bytes)
            val provider = Document(file, "Entwurf.JSON")
            val existing = arrayListOf<JSONObject>()
            val result =
                PromptFiles.read(
                    ContentResolver.wrap(provider),
                    Uri.parse("content://document/file"),
                    existing,
                )
            assertEquals("Entwurf.JSON", result.getString("name"))
            assertEquals("application/json", result.getString("mime"))
            assertArrayEquals(bytes, Base64.decode(result.getString("data"), Base64.NO_WRAP))
            assertTrue(existing.isEmpty())
            assertEquals(1, provider.queries)
            assertEquals(1, provider.opens)
        } finally {
            file.delete()
        }
    }

    @Test
    fun countAndInvalidNameAreRejectedBeforeOpeningAnyDocument() {
        val file =
            File.createTempFile(
                "prompt-intake-",
                ".bin",
                InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            )
        try {
            val provider = Document(file, "../invalid")
            val resolver = ContentResolver.wrap(provider)
            val uri = Uri.parse("content://document/file")
            assertThrows(IllegalArgumentException::class.java) {
                PromptFiles.read(resolver, uri, List(16) { JSONObject() })
            }
            assertEquals(0, provider.queries)
            for (name in listOf(null, "", "a/b", "a\\b", "ä".repeat(128), "a\u0000b")) {
                provider.name = name
                assertThrows(IllegalArgumentException::class.java) {
                    PromptFiles.read(resolver, uri, emptyList())
                }
            }
            assertEquals(0, provider.opens)
        } finally {
            file.delete()
        }
    }

    @Test
    fun existingDocumentBytesConsumeTheSharedBudgetAndFailuresDoNotAppend() {
        val file =
            File.createTempFile(
                "prompt-intake-",
                ".bin",
                InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            )
        try {
            val provider = Document(file, "final.txt")
            val resolver = ContentResolver.wrap(provider)
            val uri = Uri.parse("content://document/file")
            val existing =
                arrayListOf(
                    JSONObject()
                        .put(
                            "data",
                            Base64.encodeToString(ByteArray(4 * 1024 * 1024 - 1), Base64.NO_WRAP),
                        )
                )
            file.writeBytes(byteArrayOf(7))
            assertArrayEquals(
                byteArrayOf(7),
                Base64.decode(
                    PromptFiles.read(resolver, uri, existing).getString("data"),
                    Base64.NO_WRAP,
                ),
            )
            file.writeBytes(byteArrayOf(7, 8))
            assertThrows(Exception::class.java) { PromptFiles.read(resolver, uri, existing) }
            assertEquals(1, existing.size)
        } finally {
            file.delete()
        }
    }
}
