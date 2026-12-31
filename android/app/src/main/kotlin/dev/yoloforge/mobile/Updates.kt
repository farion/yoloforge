package dev.yoloforge.mobile

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import io.ktor.client.HttpClient
import io.ktor.http.contentLength
import java.io.File
import java.io.FileOutputStream
import java.net.URI
import java.security.MessageDigest
import java.util.Locale
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.json.JSONObject

/** Explicit update downloads. Public requests never receive Factory credentials. */
internal object Updates {
    const val REPOSITORY = "farion/yoloforge"

    fun latest(): JSONObject {
        val metadata =
            download("https://api.github.com/repos/$REPOSITORY/releases/latest", 2 * 1024 * 1024)
        return AppRelease.fromGithub(JSONObject(String(metadata, Charsets.UTF_8))).toJson()
    }

    fun download(url: String, maximum: Int, client: HttpClient = androidHttp): ByteArray =
        runBlocking {
            var target = url
            repeat(5) {
                val uri = URI(target)
                if (
                    uri.scheme != "https" ||
                        uri.userInfo != null ||
                        uri.fragment != null ||
                        uri.host !in
                            listOf(
                                "api.github.com",
                                "github.com",
                                "release-assets.githubusercontent.com",
                                "objects.githubusercontent.com",
                            )
                )
                    throw Exception("Unzulaessiges Update-Downloadziel")
                val bytes =
                    client.exchangeHttp(
                        target,
                        headers = mapOf("User-Agent" to "YoloForge-Android"),
                        socketMillis = 30_000,
                    ) { response ->
                        val status = response.status.value
                        if (status in 300..399) {
                            val location =
                                response.headers["Location"]
                                    ?: throw Exception("Ungueltige Downloadumleitung")
                            target = uri.resolve(location).toString()
                            response.cancel()
                            return@exchangeHttp null
                        }
                        if (status != 200) throw Exception("Release-Download HTTP $status")
                        if ((response.contentLength() ?: -1L) > maximum)
                            throw Exception("Update groesser als erlaubt")
                        response.readBytesLimited(maximum)
                    }
                if (bytes != null) return@runBlocking bytes
            }
            throw Exception("Zu viele Downloadumleitungen")
        }

    fun digest(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") {
            String.format(Locale.ROOT, "%02x", it.toInt() and 255)
        }

    fun checksum(text: String, name: String): String {
        val parts = text.trim().split(Regex("\\s+"))
        if (parts.size != 2 || !parts[0].matches(Regex("[0-9a-f]{64}")) || parts[1] != name) {
            throw Exception("Ungueltige APK-Pruefsumme")
        }
        return parts[0]
    }

    fun fetch(context: Context, release: JSONObject): File {
        val hash =
            checksum(
                String(download(release.getString("sha256"), 4096), Charsets.UTF_8),
                release.getString("name"),
            )
        val bytes = download(release.getString("apk"), 64 * 1024 * 1024)
        if (hash != digest(bytes)) throw Exception("APK-Pruefsumme stimmt nicht")
        val target = File(context.cacheDir, "release-update.apk")
        val temporary = File.createTempFile("update-", ".apk", context.cacheDir)
        try {
            FileOutputStream(temporary).use {
                it.write(bytes)
                it.fd.sync()
            }
            verify(context, temporary)
            if (!temporary.renameTo(target)) throw Exception("APK konnte nicht gespeichert werden")
            return target
        } finally {
            temporary.delete()
        }
    }

    @Suppress("DEPRECATION")
    fun verify(context: Context, file: File) {
        val manager = context.packageManager
        val flags =
            if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES
            else PackageManager.GET_SIGNATURES
        val archive = manager.getPackageArchiveInfo(file.absolutePath, flags)
        val installed = manager.getPackageInfo(context.packageName, flags)
        if (archive == null || context.packageName != archive.packageName)
            throw Exception("APK ist nicht YoloForge")
        val version =
            if (Build.VERSION.SDK_INT >= 28) archive.longVersionCode
            else archive.versionCode.toLong()
        val current =
            if (Build.VERSION.SDK_INT >= 28) installed.longVersionCode
            else installed.versionCode.toLong()
        if (version <= current) throw Exception("Keine neuere Android-Version verfuegbar")
        val signatures =
            if (Build.VERSION.SDK_INT >= 28) archive.signingInfo?.apkContentsSigners
            else archive.signatures
        val own =
            if (Build.VERSION.SDK_INT >= 28) installed.signingInfo?.apkContentsSigners
            else installed.signatures
        if (
            signatures == null ||
                signatures.size != 1 ||
                BuildConfig.RELEASE_CERTIFICATE != digest(signatures[0].toByteArray())
        ) {
            throw Exception("APK-Signatur stimmt nicht mit dem Release-Schluessel ueberein")
        }
        if (
            own == null ||
                own.size != 1 ||
                !own[0].toByteArray().contentEquals(signatures[0].toByteArray())
        ) {
            throw Exception("Installierte App nutzt einen anderen Schluessel (z.B. Debug-Build)")
        }
    }
}
