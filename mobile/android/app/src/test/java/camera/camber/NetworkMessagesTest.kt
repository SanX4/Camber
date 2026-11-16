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
