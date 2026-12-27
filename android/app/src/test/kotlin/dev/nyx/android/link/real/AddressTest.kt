package dev.nyx.android.link.real

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.net.InetAddress

class AddressTest {
    @Test
    fun `names and addresses get the usual port`() {
        assertEquals("macbook-pro:47600", parseAddress("  macbook-pro "))
        assertEquals("studio.tail1234.ts.net:47600", parseAddress("studio.tail1234.ts.net"))
        assertEquals("100.101.102.103:47600", parseAddress("100.101.102.103"))
        assertEquals("[fd7a:115c::1]:47600", parseAddress("fd7a:115c::1"))
        assertEquals("[fd7a:115c::1]:47600", parseAddress("[fd7a:115c::1]"))
    }

    @Test
    fun `a port that is given is used`() {
        assertEquals("studio:5000", parseAddress("studio:5000"))
        assertEquals("[fd7a::1]:5000", parseAddress("[fd7a::1]:5000"))
    }

    @Test
    fun `what is no address is not taken`() {
        val wrong = listOf("", " ", ":5000", "studio:", "studio:port", "studio:0", "studio:65536", "my mac", "http://studio", "[fd7a::1", "[studio]", "[fd7a::1]5000")
        for (typed in wrong) assertNull(typed, parseAddress(typed))
    }

    @Test
    fun `of what a Mac announces, IPv4 comes first and link-local is left out`() {
        val hosts = listOf("fe80::1", "fd00::5", "192.168.1.20", "169.254.3.4").map(InetAddress::getByName)
        assertEquals(listOf("192.168.1.20:47600", "[fd00:0:0:0:0:0:0:5]:47600"), dialable(hosts, 47600))
    }

    @Test
    fun `a Mac can list more hosts`() {
        assertEquals(
            listOf("100.64.0.7:47600", "studio.ts.net:47600", "[fd7a::1]:47600"),
            announced("100.64.0.7, studio.ts.net,,fd7a::1,no host", 47600),
        )
        assertEquals(emptyList<String>(), announced("", 47600))
    }
}
