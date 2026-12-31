package dev.yoloforge.mobile

import org.json.JSONObject

/** Typed, validated public release metadata, separate from authenticated Factory transport. */
internal data class AppRelease(
    val tag: String,
    val name: String,
    val apk: String,
    val checksumUrl: String,
) {
    fun toJson(): JSONObject =
        JSONObject().put("tag", tag).put("name", name).put("apk", apk).put("sha256", checksumUrl)

    companion object {
        fun fromGithub(release: JSONObject): AppRelease {
            if (release.optBoolean("draft") || release.optBoolean("prerelease")) {
                throw Exception("Kein stabiles Release verfuegbar")
            }
            val tag = release.getString("tag_name")
            if (!tag.matches(Regex("v[0-9]+\\.[0-9]+\\.[0-9]+")))
                throw Exception("Ungueltige Release-Version")
            val name = "yoloforge-android-$tag.apk"
            val assets = release.getJSONArray("assets")
            var apk: String? = null
            var checksum: String? = null
            for (i in 0 until assets.length()) {
                val asset = assets.getJSONObject(i)
                when (asset.getString("name")) {
                    name -> {
                        if (apk != null) throw Exception("Mehrdeutiges APK")
                        apk = asset.getString("browser_download_url")
                    }
                    "$name.sha256" -> {
                        if (checksum != null) throw Exception("Mehrdeutige Pruefsumme")
                        checksum = asset.getString("browser_download_url")
                    }
                }
            }
            if (apk == null || checksum == null)
                throw Exception("Dieses Release enthaelt noch kein signiertes Android-APK")
            val prefix = "https://github.com/${Updates.REPOSITORY}/releases/download/$tag/"
            if (apk != prefix + name || checksum != prefix + name + ".sha256") {
                throw Exception("Unerwartete Release-Asset-Adresse")
            }
            return AppRelease(tag, name, apk, checksum)
        }
    }
}
