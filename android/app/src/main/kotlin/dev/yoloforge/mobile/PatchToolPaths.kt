package dev.yoloforge.mobile

import org.json.JSONObject

/** File labels only; compact call rows do not project patch bodies or tool output. */
internal object PatchToolPaths {
    fun summary(part: JSONObject, input: Any?): String? {
        val paths = linkedSetOf<String>()
        fun add(path: String?) {
            if (!path.isNullOrBlank()) paths.add(path)
        }
        val files = part.optJSONObject("state")?.optJSONObject("metadata")?.optJSONArray("files")
        if (files != null)
            for (i in 0 until files.length()) {
                val file = files.optJSONObject(i)
                add(
                    (file?.opt("file") as? String)
                        ?: (file?.opt("path") as? String)
                        ?: (file?.opt("filePath") as? String)
                )
            }
        val text = (input as? JSONObject)?.opt("patchText") as? String ?: input as? String
        val prefixes =
            listOf("*** Update File: ", "*** Add File: ", "*** Delete File: ", "*** Move to: ")
        text?.lineSequence()?.forEach { line ->
            prefixes.firstOrNull { line.startsWith(it) }?.let { add(line.removePrefix(it)) }
        }
        return paths.takeIf { it.isNotEmpty() }?.joinToString(", ")
    }
}
