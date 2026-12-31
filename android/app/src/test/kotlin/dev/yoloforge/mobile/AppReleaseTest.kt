package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class AppReleaseTest {
    private val name = "yoloforge-android-v1.2.3.apk"
    private val prefix = "https://github.com/farion/yoloforge/releases/download/v1.2.3/"

    private fun metadata() =
        JSONObject()
            .put("tag_name", "v1.2.3")
            .put(
                "assets",
                JSONArray()
                    .put(asset(name, prefix + name))
                    .put(asset("$name.sha256", "$prefix$name.sha256")),
            )

    private fun asset(name: String, url: String) =
        JSONObject().put("name", name).put("browser_download_url", url)

    @Test
    fun stableReleaseMetadataUsesOnlyExactPublicAssets() {
        val release = AppRelease.fromGithub(metadata())
        assertEquals("v1.2.3", release.tag)
        assertEquals(name, release.name)
        assertEquals(prefix + name, release.apk)
        assertEquals("$prefix$name.sha256", release.checksumUrl)
        assertEquals(release.apk, release.toJson().getString("apk"))
    }

    @Test
    fun ambiguousMissingUnstableOrUnexpectedAssetsAreRejectedBeforeDownload() {
        val fixtures =
            listOf(
                metadata().put("draft", true),
                metadata().put("prerelease", true),
                metadata().put("tag_name", "v1.2.3-beta"),
                metadata().put("assets", JSONArray().put(asset(name, prefix + name))),
                metadata().apply { getJSONArray("assets").put(asset(name, prefix + name)) },
                metadata().apply {
                    getJSONArray("assets")
                        .getJSONObject(0)
                        .put("browser_download_url", "https://other.example/$name")
                },
            )
        for (fixture in fixtures) assertThrows(Exception::class.java) {
            AppRelease.fromGithub(fixture)
        }
    }
}
