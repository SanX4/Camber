package camera.camber

import android.provider.Settings
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Midnight blue-black surfaces, one cobalt accent for choices and the main action, and coral only for
 * what is on air. The same tokens as the Windows app (crates/camber-app/ui/theme.slint). No gradients.
 */
object Ink {
    val Background = Color(0xFF0B0D12)
    val Surface = Color(0xFF13161D)
    val Surface2 = Color(0xFF191D26)
    val Surface3 = Color(0xFF222733)
    val Border = Color(0xFF20242E)
    val BorderStrong = Color(0xFF2F3542)
    val Text = Color(0xFFEEF1F6)
    val Text2 = Color(0xFFAAB2C0)
    val Text3 = Color(0xFF7C8597)
    val Accent = Color(0xFF7AA2FF)
    val AccentSoft = Color(0xFF141C2E)
    val AccentLine = Color(0xFF2A3D66)
    val OnAccent = Color(0xFF08101F)
    val Live = Color(0xFFFF7A66)
    val LiveSoft = Color(0xFF3A1E19)
    val LiveLine = Color(0xFF6A3128)
    val Danger = Color(0xFFF26D6D)
    val DangerSoft = Color(0xFF2E1817)
}

object Motion {
    /** Material's emphasized deceleration: fast out of the gate, a long soft landing. */
    val Emphasized = CubicBezierEasing(0.2f, 0f, 0f, 1f)
    const val QUICK = 140
    const val MEDIUM = 240
    const val SLOW = 420
}

object Corners {
    val Panel = RoundedCornerShape(24.dp)
    val Tile = RoundedCornerShape(20.dp)
    val Control = RoundedCornerShape(14.dp)
    val Segment = RoundedCornerShape(10.dp)
}

/** False when the user turned animations off in Android's settings; looping motion stops then. */
@Composable fun animationsEnabled(): Boolean {
    val context = LocalContext.current
    return remember {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) != 0f
    }
}

private val Scheme = darkColorScheme(
    primary = Ink.Accent, onPrimary = Ink.OnAccent,
    primaryContainer = Ink.AccentSoft, onPrimaryContainer = Ink.Accent,
    secondary = Ink.Accent, onSecondary = Ink.OnAccent,
    secondaryContainer = Ink.AccentSoft, onSecondaryContainer = Ink.Accent,
    tertiary = Ink.Live, onTertiary = Ink.OnAccent,
    background = Ink.Background, onBackground = Ink.Text,
    surface = Ink.Surface, onSurface = Ink.Text,
    surfaceVariant = Ink.Surface2, onSurfaceVariant = Ink.Text2,
    surfaceTint = Ink.Surface,
    surfaceDim = Ink.Background, surfaceBright = Ink.Surface3,
    surfaceContainerLowest = Ink.Background, surfaceContainerLow = Ink.Surface,
    surfaceContainer = Ink.Surface, surfaceContainerHigh = Ink.Surface2,
    surfaceContainerHighest = Ink.Surface3,
    inverseSurface = Ink.Text, inverseOnSurface = Ink.Background, inversePrimary = Ink.AccentLine,
    outline = Ink.BorderStrong, outlineVariant = Ink.Border,
    error = Ink.Danger, onError = Ink.OnAccent,
    errorContainer = Ink.DangerSoft, onErrorContainer = Ink.Danger,
    scrim = Color.Black,
)

private val Type = Typography().let { base ->
    base.copy(
        headlineSmall = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.2).sp),
        titleLarge = TextStyle(fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.2).sp),
        titleMedium = TextStyle(fontSize = 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold),
        bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 23.sp),
        bodyMedium = TextStyle(fontSize = 15.sp, lineHeight = 22.sp),
        bodySmall = TextStyle(fontSize = 13.sp, lineHeight = 18.sp),
        labelLarge = TextStyle(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold),
    )
}

@Composable fun CamberTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = Scheme,
        typography = Type,
        shapes = Shapes(small = Corners.Control, medium = Corners.Tile, large = Corners.Panel),
        content = content,
    )
}
