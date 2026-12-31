package dev.yoloforge.mobile

import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import okhttp3.RequestBody
import okio.BufferedSink

internal val androidHttp =
    HttpClient(OkHttp) {
        configureTransport()
        engine {
            config {
                followRedirects(false)
                followSslRedirects(false)
                retryOnConnectionFailure(false)
                // OkHttp can still replay a 503 with Retry-After: 0 or a coalesced HTTP/2 421.
                addInterceptor { chain ->
                    val request = chain.request()
                    val body = request.body
                    if (body == null) chain.proceed(request)
                    else
                        chain.proceed(
                            request.newBuilder().method(request.method, OneShot(body)).build()
                        )
                }
            }
        }
    }

private class OneShot(private val body: RequestBody) : RequestBody() {
    override fun isOneShot() = true

    override fun contentType() = body.contentType()

    override fun contentLength() = body.contentLength()

    override fun writeTo(sink: BufferedSink) = body.writeTo(sink)
}
