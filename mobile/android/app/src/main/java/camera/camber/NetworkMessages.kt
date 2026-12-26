package camera.camber

import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException

private const val UNREACHABLE_PC =
    "Your PC didn't respond. Check that both are on the same Wi-Fi or network, and that Windows has " +
        "this network set to Private (Settings > Network & internet). Then create a new QR code on your PC."

/**
 * Returns plain guidance when the PC could not be reached at all (timeout, refused, no route),
 * which is what happens when the Windows network profile is Public and its firewall rules do not
 * apply. Returns null for every other failure so callers keep their existing, more specific text,
 * for example certificate mismatches or an expired pairing code.
 */
fun describeConnectionFailure(failure: Throwable): String? {
    var current: Throwable? = failure
    var depth = 0
    while (current != null && depth++ < 8) {
        if (current is SocketTimeoutException || current is ConnectException ||
            current is NoRouteToHostException || current is UnknownHostException) return UNREACHABLE_PC
        current = current.cause
    }
    return null
}

/**
 * Words a `pause` or `stop` from the PC from the phone's side. The PC sends a reason code with
 * each one; PCs older than the codes send none and get the general wording.
 */
fun describeStop(reason: String?, pcMessage: String?): String = when (reason) {
    "windowsLocked" -> "Your PC locked or went to sleep, so sharing stopped. Tap Start to share again."
    "windowsSigningOut" -> "Your PC is signing out, so sharing stopped."
    "stoppedOnPc" -> "Stopped on your PC. Tap Start to share again."
    "pausedOnPc" -> "Paused on your PC. Tap Start to share again."
    "stoppedOnPhone" -> "Camera stopped. Tap Start to share again."
    "pausedOnPhone" -> "Camera paused. No video is being shared."
    "outOfFocus" -> "Out of focus. Camera paused. Tap Start to resume."
    "connectionExpired" -> "The connection to your PC timed out, so sharing stopped."
    "pairingRemoved" -> PAIRING_REMOVED
    "pcClosed" -> "Camber closed on your PC. This phone reconnects when it opens again."
    "pcError" -> pcMessage?.takeIf { it.isNotBlank() }?.let { "Your PC stopped sharing: $it" } ?: "Your PC stopped sharing because of a problem."
    else -> "Camera stopped on your PC. Tap Start to share again."
}

const val PAIRING_REMOVED = "Your PC removed this phone. Scan a new code in Camber on your PC to connect again."

/** What a refused connection means, from the HTTP status the PC answered with. */
fun describeRefusal(code: Int): String? = when (code) {
    401 -> PAIRING_REMOVED
    409 -> "Another phone is connected to your PC. Stop it there, then reconnect."
    else -> null
}

/** The PC's identity no longer matches the pairing (it was reinstalled or reset): only a new pairing helps. */
fun describeIdentityFailure(failure: Throwable): String? {
    var current: Throwable? = failure
    var depth = 0
    while (current != null && depth++ < 8) {
        if (current is java.security.cert.CertificateException) return current.message?.takeIf { it.isNotBlank() } ?: "Your PC's identity changed. Pair again."
        current = current.cause
    }
    return null
}

/** Seconds to wait before reconnect attempt [attempt] (0-based): quick at first, then every 15 s. */
fun reconnectDelaySeconds(attempt: Int): Long = when {
    attempt <= 0 -> 1
    attempt >= 4 -> 15
    else -> 1L shl attempt
}
