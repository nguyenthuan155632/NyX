package dev.nyx.android.link.real

import org.junit.Assert.assertEquals
import org.junit.Test

class AddressTest {
    private val rules = DialRules(local = false)

    private fun dials(typed: String, addr: String) = assertEquals(typed, Dial.At(addr), rules.read(typed))

    @Test
    fun `names and addresses of a tailnet get the usual port`() {
        dials("  macbook-pro ", "macbook-pro:47600")
        dials("2nd-mac", "2nd-mac:47600")
        dials("Studio.Tail1234.ts.net", "studio.tail1234.ts.net:47600")
        dials("100.101.102.103", "100.101.102.103:47600")
        dials("fd7a:115c:a1e0::1", "[fd7a:115c:a1e0::1]:47600")
        dials("[fd7a:115c:a1e0::1]", "[fd7a:115c:a1e0::1]:47600")
    }

    @Test
    fun `a port that is given is used`() {
        dials("studio:5000", "studio:5000")
        dials("studio.tail1234.ts.net:47601", "studio.tail1234.ts.net:47601")
        dials("[fd7a:115c:a1e0::1]:5000", "[fd7a:115c:a1e0::1]:5000")
    }

    @Test
    fun `the range of Tailscale ends where it ends`() {
        for (inside in listOf("100.64.0.0", "100.127.255.255")) dials(inside, "$inside:47600")
        for (outside in listOf("100.63.255.255", "100.128.0.0", "101.64.0.1")) {
            assertEquals(outside, Dial.Elsewhere, rules.read(outside))
        }
    }

    @Test
    fun `nothing outside of a tailnet is dialled`() {
        val elsewhere = listOf(
            "192.168.1.20", "10.0.0.7", "172.16.3.4", "8.8.8.8", "example.com", "ts.net.example.com", "evil-ts.net",
            "studio.local", "localhost", "127.0.0.1", "10.0.2.2", "::1", "fd00::5", "fd7a:115c::1", "fe80::1",
            // What some resolvers read as an IPv4 address, whatever it looks like.
            "3232235777", "0xc0a80101", "192.168.257", "0x64.0x40.0.1", "100.064.0.1", "100.64.1",
        )
        for (typed in elsewhere) assertEquals(typed, Dial.Elsewhere, rules.read(typed))
    }

    @Test
    fun `a debug build reaches the stand-in Mac as well, and still no other`() {
        val debug = DialRules(local = true)
        for (host in listOf("localhost", "127.0.0.1", "10.0.2.2")) assertEquals(Dial.At("$host:47601"), debug.read("$host:47601"))
        assertEquals(Dial.Elsewhere, debug.read("192.168.1.20"))
    }

    @Test
    fun `what is no address is not taken`() {
        val wrong = listOf("", " ", ":5000", "studio:", "studio:port", "studio:0", "studio:65536", "my mac", "http://studio", "[fd7a::1", "[studio]", "[fd7a::1]5000", "studió")
        for (typed in wrong) assertEquals(typed, Dial.NoAddress, rules.read(typed))
    }

    @Test
    fun `of the hosts in a link those of the tailnet stay, in their order`() {
        val addrs = listOf("studio.tail1234.ts.net:47600", "192.168.1.20:47600", "100.64.0.7:47600", "studio.tail1234.ts.net:47600")
        assertEquals(listOf("studio.tail1234.ts.net:47600", "100.64.0.7:47600"), rules.among(addrs))
    }

    @Test
    fun `the usual port is left out for the user`() {
        assertEquals("studio.tail1234.ts.net", shortAddress("studio.tail1234.ts.net:47600"))
        assertEquals("studio:47601", shortAddress("studio:47601"))
    }
}
