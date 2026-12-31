package dev.yoloforge.mobile

import java.net.InetAddress
import org.junit.Assert.*
import org.junit.Test

class FactoryRouteTest {
    @Test
    fun allResolvedAddressesMustBePublicAndEmptyResultsNeverMeanInternet() {
        val v4 = InetAddress.getByAddress(byteArrayOf(8, 8, 8, 8))
        val v6 = InetAddress.getByName("2606:4700:4700::1111")
        val local = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))
        assertTrue(FactoryRoute.allPublic(v4, v6))
        assertFalse(FactoryRoute.allPublic())
        assertFalse(FactoryRoute.allPublic(v4, local))
    }

    @Test
    fun ipv4PrivateSharedDocumentationAndReservedRangesRetainTheirBoundaries() {
        for (ip in
            listOf(
                "0.1.2.3",
                "10.1.2.3",
                "127.1.2.3",
                "100.64.0.0",
                "100.127.255.255",
                "169.254.1.2",
                "172.16.0.0",
                "172.31.255.255",
                "192.168.1.2",
                "192.0.2.1",
                "192.88.99.1",
                "198.18.0.0",
                "198.19.255.255",
                "198.51.100.1",
                "203.0.113.1",
                "224.1.2.3",
                "255.255.255.255",
            )) assertFalse(ip, FactoryRoute.publicAddress(InetAddress.getByName(ip)))
        for (ip in
            listOf(
                "8.8.8.8",
                "100.63.255.255",
                "100.128.0.0",
                "172.15.255.255",
                "172.32.0.0",
                "198.20.0.0",
            )) assertTrue(ip, FactoryRoute.publicAddress(InetAddress.getByName(ip)))
    }

    @Test
    fun ipv6RetainsGlobalUnicastAndProtocolDocumentationExclusions() {
        for (ip in
            listOf(
                "::1",
                "fc00::1",
                "fe80::1",
                "ff02::1",
                "2001:db8::1",
                "2001:1ff::1",
                "3fff:fff::1",
            )) assertFalse(ip, FactoryRoute.publicAddress(InetAddress.getByName(ip)))
        for (ip in
            listOf("2001:4860:4860::8888", "2606:4700:4700::1111", "3fff:1000::1")) assertTrue(
            ip,
            FactoryRoute.publicAddress(InetAddress.getByName(ip)),
        )
    }

    @Test
    fun absentMalformedAndLoopbackEndpointsNeverIndicateInternetRouting() {
        assertFalse(FactoryRoute.internet(null))
        assertFalse(FactoryRoute.internet("not a valid URI"))
        assertFalse(FactoryRoute.internet("http://127.0.0.1:1234"))
    }
}
