package dev.yoloforge.mobile

import android.net.Uri
import android.util.Base64
import java.io.ByteArrayInputStream
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows

@RunWith(RobolectricTestRunner::class)
class DocumentAttachmentsTest {
    private fun registerImageProvider() {
        val provider =
            object : android.content.ContentProvider() {
                override fun onCreate() = true

                override fun getType(uri: Uri) = "image/png"

                override fun query(
                    uri: Uri,
                    projection: Array<out String>?,
                    selection: String?,
                    selectionArgs: Array<out String>?,
                    sortOrder: String?,
                ) = null

                override fun insert(uri: Uri, values: android.content.ContentValues?) = null

                override fun delete(
                    uri: Uri,
                    selection: String?,
                    selectionArgs: Array<out String>?,
                ) = 0

                override fun update(
                    uri: Uri,
                    values: android.content.ContentValues?,
                    selection: String?,
                    selectionArgs: Array<out String>?,
                ) = 0
            }
        org.robolectric.shadows.ShadowContentResolver.registerProviderInternal(
            "screenshots",
            provider,
        )
    }

    @Test
    fun largeImagesAndFourImagesAtTheBoundaryKeepTheirOriginalBytes() {
        val images = mutableListOf<JSONObject>()
        val resolver = RuntimeEnvironment.getApplication().contentResolver
        val attachments = DocumentAttachments(resolver)
        registerImageProvider()
        repeat(4) { index ->
            val bytes = ByteArray(8 * 1024 * 1024) { (it + index).toByte() }
            val uri = Uri.parse("content://screenshots/$index")
            Shadows.shadowOf(resolver).registerInputStream(uri, ByteArrayInputStream(bytes))
            attachments.appendImage(uri, images)
            assertArrayEquals(bytes, Base64.decode(images.last().getString("data"), Base64.NO_WRAP))
            assertArrayEquals(bytes, promptImageBytes(images.last()))
        }
        assertEquals(4, images.size)
    }

    @Test
    fun oversizedImageReportsFullTotalAndDoesNotMutateTheDraft() {
        val resolver = RuntimeEnvironment.getApplication().contentResolver
        registerImageProvider()
        val images =
            mutableListOf(
                JSONObject().put("data", Base64.encodeToString(ByteArray(1024), Base64.NO_WRAP))
            )
        val uri = Uri.parse("content://screenshots/oversized")
        val bytes = ByteArray(32 * 1024 * 1024 + 1)
        Shadows.shadowOf(resolver).registerInputStream(uri, ByteArrayInputStream(bytes))
        val failure =
            assertThrows(IllegalStateException::class.java) {
                DocumentAttachments(resolver).appendImage(uri, images)
            }
        assertTrue(failure.message!!.contains("33555457 Bytes"))
        assertTrue(failure.message!!.contains("33554432 Bytes (32 MiB)"))
        assertEquals(1, images.size)
    }
}
