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
