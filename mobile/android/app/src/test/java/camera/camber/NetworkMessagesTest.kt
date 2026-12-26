package camera.camber
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.security.cert.CertificateException

class NetworkMessagesTest {
    @Test fun unreachablePcGetsActionableGuidance() {
        for (failure in listOf<Throwable>(SocketTimeoutException("failed to connect to /192.168.1.83 (port 47771) after 10000ms"),
            ConnectException("refused"), NoRouteToHostException("no route"), UnknownHostException("pc"))) {
            val message = describeConnectionFailure(failure)
            assertNotNull(failure.toString(), message)
            assertTrue(message!!.contains("Private"))
            assertFalse("The raw network error must not leak into the message.", message.contains("10000ms"))
        }
    }
    @Test fun wrappedTimeoutIsRecognized() {
        assertNotNull(describeConnectionFailure(IOException("outer", IllegalStateException("middle", SocketTimeoutException()))))
    }
    @Test fun otherFailuresKeepTheirOwnMessage() {
        assertNull(describeConnectionFailure(CertificateException("PC identity changed. Pair again.")))
        assertNull(describeConnectionFailure(IllegalArgumentException("Pairing code expired")))
        assertNull(describeConnectionFailure(IOException("unexpected end of stream")))
    }
    @Test fun cyclicCauseChainTerminates() {
        val a = RuntimeException("a"); val b = RuntimeException("b", a); a.initCause(b)
        assertNull(describeConnectionFailure(a))
    }
}

class StopMessagesTest {
    @Test fun everyReasonFromThePcHasItsOwnWords() {
        val reasons = listOf("windowsLocked", "windowsSigningOut", "stoppedOnPc", "pausedOnPc", "stoppedOnPhone", "pausedOnPhone",
            "outOfFocus", "connectionExpired", "pairingRemoved", "pcClosed", "pcError")
        val words = reasons.map { describeStop(it, null) }
        assertEquals("each reason reads differently", reasons.size, words.toSet().size)
        assertTrue(describeStop("windowsLocked", null).contains("locked"))
    }
    @Test fun olderPcsWithoutAReasonKeepTheGeneralWording() {
        assertEquals("Camera stopped on your PC. Tap Start to share again.", describeStop(null, "anything"))
        assertEquals(describeStop(null, null), describeStop("somethingNew", null))
    }
    @Test fun aPcErrorCarriesThePcsOwnMessage() {
        assertTrue(describeStop("pcError", "Media engine stopped. Restart Camber.").contains("Media engine stopped"))
        assertFalse(describeStop("pcError", " ").contains(": "))
    }
    @Test fun refusalsThatNeedTheUserStopRetrying() {
        assertEquals(PAIRING_REMOVED, describeRefusal(401))
        assertNotNull(describeRefusal(409))
        assertNull(describeRefusal(500))
    }
    @Test fun reconnectBacksOffToFifteenSeconds() {
        assertEquals(listOf(1L, 2L, 4L, 8L, 15L, 15L), (0..5).map(::reconnectDelaySeconds))
    }
}

class IdentityFailureTest {
    @Test fun aChangedPcIdentityIsFoundInsideTheTlsError() {
        val tls = javax.net.ssl.SSLHandshakeException("handshake").apply { initCause(java.security.cert.CertificateException("PC identity changed. Pair again.")) }
        assertEquals("PC identity changed. Pair again.", describeIdentityFailure(tls))
        assertNull(describeIdentityFailure(java.net.ConnectException("refused")))
    }
}
