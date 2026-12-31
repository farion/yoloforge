package dev.yoloforge.mobile

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/** One read-only APK; access requires an explicit Android URI grant. */
class UpdateProvider : ContentProvider() {
    private fun file(uri: Uri): File {
        if (
            uri.authority != "${BuildConfig.APPLICATION_ID}.updates" ||
                uri.path != "/release-update.apk" ||
                uri.query != null
        )
            throw FileNotFoundException()
        return File(requireNotNull(context).cacheDir, "release-update.apk")
    }

    override fun onCreate(): Boolean = true

    override fun getType(uri: Uri): String = "application/vnd.android.package-archive"

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw FileNotFoundException("Read only")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? =
        try {
            val file = file(uri)
            val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
            MatrixCursor(columns).apply {
                addRow(
                    columns
                        .map {
                            when (it) {
                                OpenableColumns.DISPLAY_NAME -> "YoloForge.apk"
                                OpenableColumns.SIZE -> file.length()
                                else -> null
                            }
                        }
                        .toTypedArray<Any?>()
                )
            }
        } catch (_: FileNotFoundException) {
            null
        }

    override fun insert(uri: Uri, values: ContentValues?): Uri =
        throw UnsupportedOperationException()

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ): Int = throw UnsupportedOperationException()
}
