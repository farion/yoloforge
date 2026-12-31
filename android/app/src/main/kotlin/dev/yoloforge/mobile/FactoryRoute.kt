package dev.yoloforge.mobile

import java.net.InetAddress
import java.net.Proxy
import java.net.ProxySelector
import java.net.URI

internal object FactoryRoute {
    fun internet(endpoint: String?): Boolean =
        try {
            val uri = URI(endpoint)
            val selector = ProxySelector.getDefault()
            if (selector != null && selector.select(uri).any { it.type() != Proxy.Type.DIRECT })
                false
            else allPublic(*InetAddress.getAllByName(uri.host))
        } catch (_: Exception) {
            false
        }

    fun allPublic(vararg addresses: InetAddress): Boolean =
        addresses.isNotEmpty() && addresses.all(::publicAddress)

    fun publicAddress(address: InetAddress): Boolean {
        val bytes = address.address
        val a = bytes[0].toInt() and 255
        val b = bytes[1].toInt() and 255
        val c = bytes[2].toInt() and 255
        if (bytes.size == 4) {
            return !(a == 0 ||
                a == 10 ||
                a == 127 ||
                a >= 224 ||
                a == 100 && b in 64..127 ||
                a == 169 && b == 254 ||
                a == 172 && b in 16..31 ||
                a == 192 && (b == 168 || b == 0 && c == 2 || b == 88 && c == 99) ||
                a == 198 && (b == 18 || b == 19 || b == 51 && c == 100) ||
                a == 203 && b == 0 && c == 113)
        }
        val first = (a shl 8) or b
        val second = (c shl 8) or (bytes[3].toInt() and 255)
        return first in 0x2000..0x3fff &&
            !(first == 0x2001 && (second <= 0x01ff || second == 0x0db8)) &&
            !(first == 0x3fff && second < 0x1000)
    }
}
