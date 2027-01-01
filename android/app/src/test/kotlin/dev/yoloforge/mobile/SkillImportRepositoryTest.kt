package dev.yoloforge.mobile

import android.Manifest
import android.content.ContentProvider
import android.content.ContentValues
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import java.io.File
import java.io.FileNotFoundException
import java.nio.charset.CharacterCodingException
import java.util.concurrent.ConcurrentHashMap
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.yaml.snakeyaml.error.YAMLException

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SkillImportRepositoryTest {
    private lateinit var provider: SkillDocuments
    private val repository
        get() = SkillImportRepository(RuntimeEnvironment.getApplication())

    @Before
    fun documents() {
        provider =
            Robolectric.buildContentProvider(SkillDocuments::class.java)
                .create(
                    ProviderInfo().apply {
                        authority = AUTHORITY
                        exported = true
                        grantUriPermissions = true
                        readPermission = Manifest.permission.MANAGE_DOCUMENTS
                        writePermission = Manifest.permission.MANAGE_DOCUMENTS
                    }
                )
                .get()
    }

    @After
    fun removeDocumentFiles() {
        provider.temporaryFiles.forEach { it.delete() }
    }

    @Test
    fun singleDocumentReadsUtf8YamlAndPreservesTheOriginalFile() {
        val source =
            "\uFEFF---\nname: example-skill\ndescription: >-\n  Parse YAML: safely,\n  including ünicode.\n---\n# Skill\n"
        provider.files["root/SKILL.md"] = source.toByteArray()
        val bundle = repository.read(document("root/SKILL.md"), false)
        assertEquals("example-skill", bundle.name)
        assertEquals("Parse YAML: safely, including ünicode.", bundle.description)
        assertEquals(mapOf("SKILL.md" to source), bundle.files)
    }

    @Test
    fun directoryReadsAllRegularFilesWithRelativeNames() {
        provider.files["root/SKILL.md"] = validSkill().toByteArray()
        provider.files["root/scripts/run.py"] = "print('ok')".toByteArray()
        val bundle =
            repository.read(DocumentsContract.buildTreeDocumentUri(AUTHORITY, "root"), true)
        assertEquals(setOf("SKILL.md", "scripts/run.py"), bundle.files.keys)
        assertEquals("print('ok')", bundle.files["scripts/run.py"])
    }

    @Test
    fun unsafeYamlTagsAndDuplicateMetadataAreRejected() {
        listOf(
                "---\nname: one\nname: two\ndescription: Example\n---\n# Skill",
                "---\nname: example\ndescription: !!java.net.URL [https://example.com]\n---\n# Skill",
            )
            .forEach { source ->
                provider.files["root/SKILL.md"] = source.toByteArray()
                assertThrows(YAMLException::class.java) {
                    repository.read(document("root/SKILL.md"), false)
                }
            }
    }

    @Test
    fun invalidUtf8HiddenFilesAndOversizedBundlesAreRejected() {
        provider.files["root/SKILL.md"] = byteArrayOf(0xc3.toByte(), 0x28)
        assertThrows(CharacterCodingException::class.java) {
            repository.read(document("root/SKILL.md"), false)
        }
        provider.files["root/SKILL.md"] = validSkill().toByteArray()
        provider.files["root/.private"] = "hidden".toByteArray()
        assertThrows(IllegalArgumentException::class.java) {
            repository.read(DocumentsContract.buildTreeDocumentUri(AUTHORITY, "root"), true)
        }
        provider.files.remove("root/.private")
        provider.files["root/SKILL.md"] = ByteArray(SkillImport.MAX_BYTES + 1) { 65 }
        assertThrows(IllegalStateException::class.java) {
            repository.read(document("root/SKILL.md"), false)
        }
    }

    private fun document(id: String): Uri = DocumentsContract.buildDocumentUri(AUTHORITY, id)

    private fun validSkill() = "---\nname: example-skill\ndescription: Example\n---\n# Skill"

    /**
     * Document URI fixture. Robolectric dispatches legacy query directly, whereas Android bridges
     * it to DocumentsProvider's modern query overload. A raw provider exposes the same SAF data.
     */
    class SkillDocuments : ContentProvider() {
        val files = ConcurrentHashMap<String, ByteArray>()
        val temporaryFiles = mutableListOf<File>()

        override fun onCreate() = true

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor =
            if (uri.lastPathSegment == "children")
                queryChildDocuments(DocumentsContract.getDocumentId(uri), projection)
            else queryDocument(DocumentsContract.getDocumentId(uri), projection)

        override fun getType(uri: Uri): String =
            if (files.containsKey(DocumentsContract.getDocumentId(uri))) "text/plain"
            else DocumentsContract.Document.MIME_TYPE_DIR

        override fun insert(uri: Uri, values: ContentValues?): Uri? = error("Read-only fixture")

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            selectionArgs: Array<out String>?,
        ): Int = error("Read-only fixture")

        override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int =
            error("Read-only fixture")

        private fun queryDocument(documentId: String, projection: Array<out String>?): Cursor =
            cursor(projection).apply { addDocument(documentId) }

        private fun queryChildDocuments(
            parentDocumentId: String,
            projection: Array<out String>?,
        ): Cursor =
            cursor(projection).apply {
                files.keys
                    .filter { it.startsWith("$parentDocumentId/") }
                    .map {
                        "$parentDocumentId/${it.removePrefix("$parentDocumentId/").substringBefore('/')}"
                    }
                    .distinct()
                    .sorted()
                    .forEach { addDocument(it) }
            }

        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            val documentId = DocumentsContract.getDocumentId(uri)
            val bytes = files[documentId] ?: throw FileNotFoundException(documentId)
            val file = File.createTempFile("settings-document-", ".tmp")
            temporaryFiles.add(file)
            file.writeBytes(bytes)
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        }

        private fun cursor(projection: Array<out String>?) =
            MatrixCursor(
                projection
                    ?: arrayOf(
                        DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                        DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                        DocumentsContract.Document.COLUMN_MIME_TYPE,
                        DocumentsContract.Document.COLUMN_SIZE,
                    )
            )

        private fun MatrixCursor.addDocument(id: String) {
            val values =
                mapOf<String, Any>(
                    DocumentsContract.Document.COLUMN_DOCUMENT_ID to id,
                    DocumentsContract.Document.COLUMN_DISPLAY_NAME to id.substringAfterLast('/'),
                    DocumentsContract.Document.COLUMN_MIME_TYPE to
                        if (files.containsKey(id)) "text/plain"
                        else DocumentsContract.Document.MIME_TYPE_DIR,
                    DocumentsContract.Document.COLUMN_SIZE to (files[id]?.size ?: 0),
                )
            addRow(columnNames.map { values[it] }.toTypedArray())
        }
    }

    companion object {
        private const val AUTHORITY = "dev.yoloforge.settings.documents"
    }
}
