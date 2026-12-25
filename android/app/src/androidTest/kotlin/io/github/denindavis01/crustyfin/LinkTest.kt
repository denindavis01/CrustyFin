package io.github.denindavis01.crustyfin

import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.core.tryLink
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URL
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

private const val HOST = "10.0.2.2"
private const val PLAIN = "http://$HOST:8097"
private const val FAKE = "http://$HOST:18096"
private const val COUNTER = "http://$HOST:9999"

/**
 * The link through which a TV is controlled, with Android's own check of certificates. It needs both sandboxes
 * and `gate_servers.py --sockets`, and is skipped without them.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LinkTest {
    @Before fun before() {
        assumeTrue(listOf(8097, 8098, 8443, 8444, 8445, 18096, 9999).all(::answers))
        // The core has to be open, and Android's check of certificates with it.
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as CrustyApp
        runBlocking { app.graph.core.await() }
    }

    private fun answers(port: Int) = try {
        Socket().use { it.connect(InetSocketAddress(HOST, port), 1_000) }
        true
    } catch (_: IOException) {
        false
    }

    private fun ask(url: String, body: String? = null): String = (URL(url).openConnection() as HttpURLConnection).run {
        setRequestProperty("Authorization", "MediaBrowser Client=\"CrustyFin\", Device=\"Link test\", DeviceId=\"link-test\", Version=\"1\"")
        if (body != null) {
            doOutput = true
            setRequestProperty("Content-Type", "application/json")
            outputStream.use { it.write(body.toByteArray()) }
        }
        inputStream.use { it.readBytes().decodeToString() }
    }

    /** Signs in at [plain] and links to the same server by [address]. */
    private fun link(plain: String, address: String, secs: Int = 8): String {
        val answer = JSONObject(ask("$plain/Users/AuthenticateByName", """{"Username":"tester","Pw":"sandbox-only"}"""))
        return link(address, answer.getJSONObject("User").getString("Id"), answer.getString("AccessToken"), secs)
    }

    private fun link(address: String, user: String, token: String, secs: Int) =
        runBlocking { tryLink(address, user, token, secs.toULong()) }

    @Test fun itConnectsWithAndWithoutTls() {
        assertEquals("ready", link(PLAIN, PLAIN))
        assertEquals("ready", link(PLAIN, "https://$HOST:8443"))
    }

    @Test fun itConnectsBelowAPath() {
        assertEquals("ready", link("http://$HOST:8098/jf", "http://$HOST:8098/jf"))
        assertEquals("ready", link("http://$HOST:8098/jf", "https://$HOST:8443/jf"))
    }

    @Test fun aBadCertificateIsRefused() {
        assertEquals("nothing", link(PLAIN, "https://$HOST:8444", secs = 5))
        assertEquals("nothing", link(PLAIN, "https://$HOST:8445", secs = 5))
    }

    @Test fun itDoesNotFollowARedirectElsewhere() {
        ask("$FAKE/__fault", """{"redirect_socket": "$COUNTER/"}""")
        try {
            val before = ask("$COUNTER/count")
            assertEquals("blocked", link(FAKE, "0".repeat(31) + "7", "fake-token", secs = 8))
            assertEquals(before, ask("$COUNTER/count"))
        } finally {
            ask("$FAKE/__fault", "{}")
        }
    }
}
