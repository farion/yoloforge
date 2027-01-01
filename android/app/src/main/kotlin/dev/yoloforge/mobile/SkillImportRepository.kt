package dev.yoloforge.mobile

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import org.yaml.snakeyaml.LoaderOptions
import org.yaml.snakeyaml.Yaml
import org.yaml.snakeyaml.constructor.SafeConstructor

internal class SkillImportRepository(private val context: Context) {
    data class Bundle(val name: String, val description: String, val files: Map<String, String>)

    fun read(uri: Uri, folder: Boolean): Bundle {
        val root =
            if (folder) DocumentFile.fromTreeUri(context, uri)
            else DocumentFile.fromSingleUri(context, uri)
        requireNotNull(root) { "Die ausgewählte Datei ist nicht verfügbar." }
        val files = linkedMapOf<String, String>()
        var remaining = SkillImport.MAX_BYTES
        fun readFile(file: DocumentFile, path: String) {
            require(files.size < SkillImport.MAX_FILES && path !in files) {
                "Zu viele oder doppelte Skill-Dateien."
            }
            val bytes =
                requireNotNull(context.contentResolver.openInputStream(file.uri)).use {
                    try {
                        ProjectLogoRepository.bounded(it, remaining)
                    } catch (_: java.io.IOException) {
                        error(
                            "Skill-Dateien konnten nicht gelesen werden oder überschreiten 256 KiB."
                        )
                    }
                }
            require(bytes.size <= remaining) {
                "Skill-Dateien dürfen zusammen höchstens 256 KiB enthalten."
            }
            remaining -= bytes.size
            files[path] = bytes.decodeToString(throwOnInvalidSequence = true)
        }
        fun visit(directory: DocumentFile, prefix: String, depth: Int) {
            require(depth <= 8) { "Skill-Verzeichnis ist zu tief verschachtelt." }
            directory.listFiles().forEach { file ->
                val name = requireNotNull(file.name)
                require(
                    name.isNotEmpty() && '/' !in name && '\\' !in name && !name.startsWith('.')
                ) {
                    "Ungültiger Skill-Dateiname."
                }
                val path = prefix + name
                if (file.isDirectory) visit(file, "$path/", depth + 1)
                else {
                    require(file.isFile) { "Nur reguläre Skill-Dateien sind erlaubt." }
                    readFile(file, path)
                }
            }
        }
        if (folder) visit(root, "", 0)
        else {
            require(root.name == "SKILL.md") { "Bitte SKILL.md auswählen." }
            readFile(root, "SKILL.md")
        }
        SkillImport.validateFiles(files)
        val lines = files.getValue("SKILL.md").removePrefix("\uFEFF").lines()
        require(lines.firstOrNull()?.trimEnd() == "---") { "SKILL.md benötigt YAML-Metadaten." }
        val end = lines.drop(1).indexOfFirst { it.trimEnd() in listOf("---", "...") }
        // Search after the opening delimiter; YAML itself is parsed by SafeConstructor.
        require(end >= 0) { "YAML-Metadaten sind nicht abgeschlossen." }
        val metadataLines = lines.drop(1).take(end)
        val options =
            LoaderOptions().apply {
                codePointLimit = SkillImport.MAX_BYTES
                maxAliasesForCollections = 0
                isAllowDuplicateKeys = false
            }
        val metadata =
            Yaml(SafeConstructor(options)).load<Any>(metadataLines.joinToString("\n")) as? Map<*, *>
                ?: error("Ungültige YAML-Metadaten.")
        val name = metadata["name"] as? String ?: error("Skill-Name fehlt.")
        val description =
            (metadata["description"] as? String)?.trim()?.split(Regex("\\s+"))?.joinToString(" ")
                ?: error("Skill-Beschreibung fehlt.")
        require(
            name.length <= 40 &&
                name.matches(Regex("[a-z0-9]+(?:-[a-z0-9]+)*")) &&
                description.isNotBlank() &&
                description.encodeToByteArray().size <= 360 &&
                description.none(Char::isISOControl)
        ) {
            "Ungültiger Skill-Name oder Skill-Beschreibung."
        }
        return Bundle(name, description, files)
    }
}
