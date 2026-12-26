package camera.camber

import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** Sinks a little under the finger and springs back, so a press is felt before anything else moves. */
@Composable fun Modifier.pressScale(interaction: MutableInteractionSource, enabled: Boolean = true): Modifier {
    val pressed by interaction.collectIsPressedAsState()
    val scale by animateFloatAsState(
        if (pressed && enabled) 0.97f else 1f,
        spring(dampingRatio = 0.55f, stiffness = Spring.StiffnessMedium), label = "press",
    )
    return graphicsLayer { scaleX = scale; scaleY = scale }
}

/** Rises into place once, after `order` beats, when the screen first appears. */
@Composable fun Modifier.reveal(order: Int): Modifier {
    val progress = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(order * 45L)
        progress.animateTo(1f, tween(Motion.SLOW, easing = Motion.Emphasized))
    }
    return graphicsLayer {
        alpha = progress.value
        translationY = (1f - progress.value) * 14.dp.toPx()
    }
}

@Composable fun Overline(text: String, modifier: Modifier = Modifier, color: Color = Ink.Text3) {
    Text(text.uppercase(), modifier, color = color, fontSize = 11.sp, lineHeight = 14.sp,
        fontWeight = FontWeight.SemiBold, letterSpacing = 1.4.sp)
}

/** A flat graphite panel with a hairline edge; the edge eases to `edge` when the state behind it changes. */
@Composable fun Panel(modifier: Modifier = Modifier, edge: Color = Ink.Border, gap: Dp = 16.dp,
    content: @Composable ColumnScope.() -> Unit) {
    val line by animateColorAsState(edge, tween(Motion.SLOW), label = "panel edge")
    Column(
        modifier.fillMaxWidth().clip(Corners.Panel).background(Ink.Surface)
            .border(1.dp, line, Corners.Panel).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(gap), content = content,
    )
}

@Composable fun Hairline() {
    Box(Modifier.fillMaxWidth().height(1.dp).background(Ink.Border))
}

enum class ButtonKind { Primary, Secondary, Danger }

/**
 * The one button shape in the app: a full pill. Primary is champagne, Secondary a raised graphite
 * outline, Danger quiet red text for the way out. `loading` keeps the button's colour, shows a
 * spinner and ignores taps.
 */
@Composable fun CamberButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier,
    kind: ButtonKind = ButtonKind.Primary, enabled: Boolean = true, loading: Boolean = false) {
    val view = LocalView.current
    val interaction = remember { MutableInteractionSource() }
    val live = enabled || loading
    val fill by animateColorAsState(when (kind) {
        ButtonKind.Primary -> if (live) Ink.Accent else Ink.Surface3
        ButtonKind.Secondary -> Ink.Surface2
        ButtonKind.Danger -> Color.Transparent
    }, tween(Motion.MEDIUM), label = "button fill")
    val ink by animateColorAsState(when {
        kind == ButtonKind.Primary -> if (live) Ink.OnAccent else Ink.Text3
        kind == ButtonKind.Danger -> if (enabled) Ink.Danger else Ink.Text3
        else -> if (enabled) Ink.Text else Ink.Text3
    }, tween(Motion.MEDIUM), label = "button ink")
    Box(
        modifier.heightIn(min = if (kind == ButtonKind.Danger) 48.dp else 56.dp)
            .pressScale(interaction, enabled && !loading)
            .clip(CircleShape).background(fill)
            .then(if (kind == ButtonKind.Secondary) Modifier.border(1.dp, Ink.BorderStrong, CircleShape) else Modifier)
            .clickable(interaction, ripple(color = ink), enabled = enabled && !loading, role = Role.Button) {
                view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                onClick()
            }
            .padding(horizontal = 24.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            AnimatedVisibility(loading, enter = fadeIn() + expandHorizontally(), exit = fadeOut() + shrinkHorizontally()) {
                Row {
                    CircularProgressIndicator(Modifier.size(18.dp), color = ink, strokeWidth = 2.dp, trackColor = Color.Transparent)
                    Spacer(Modifier.width(12.dp))
                }
            }
            AnimatedContent(text, transitionSpec = {
                fadeIn(tween(Motion.MEDIUM, delayMillis = 60)) togetherWith fadeOut(tween(Motion.QUICK)) using SizeTransform(clip = false)
            }, label = "button label") {
                Text(it, color = ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
        }
    }
}

/** A round 48 dp button holding one glyph. */
@Composable fun RoundButton(label: String, onClick: () -> Unit, glyph: @Composable () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier.size(48.dp).pressScale(interaction).clip(CircleShape).background(Ink.Surface)
            .border(1.dp, Ink.Border, CircleShape)
            .clickable(interaction, ripple(), role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { glyph() }
}

/**
 * A row of choices with one champagne slab that glides to the chosen one. When the choice can't
 * be changed right now the slab turns neutral, so it never reads as active.
 */
@Composable fun <T> Segmented(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit,
    modifier: Modifier = Modifier, enabled: Boolean = true) {
    val view = LocalView.current
    val index = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    BoxWithConstraints(
        modifier.fillMaxWidth().height(48.dp).clip(Corners.Control).background(Ink.Background)
            .border(1.dp, Ink.Border, Corners.Control).padding(4.dp).selectableGroup(),
    ) {
        val width = maxWidth / options.size
        val offset by animateDpAsState(width * index,
            spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow), label = "segment")
        val slab by animateColorAsState(if (enabled) Ink.AccentSoft else Ink.Surface2, tween(Motion.MEDIUM), label = "slab")
        val slabEdge by animateColorAsState(if (enabled) Ink.AccentLine else Ink.Border, tween(Motion.MEDIUM), label = "slab edge")
        Box(Modifier.offset(x = offset).width(width).fillMaxHeight().clip(Corners.Segment)
            .background(slab).border(1.dp, slabEdge, Corners.Segment))
        Row(Modifier.fillMaxSize()) {
            options.forEachIndexed { i, (value, label) ->
                val chosen = i == index
                val ink by animateColorAsState(when {
                    chosen && enabled -> Ink.Accent
                    enabled -> Ink.Text2
                    chosen -> Ink.Text2
                    else -> Ink.Text3
                }, tween(Motion.MEDIUM), label = "segment ink")
                Box(
                    Modifier.weight(1f).fillMaxHeight().clip(Corners.Segment)
                        .selectable(chosen, enabled = enabled, role = Role.RadioButton) {
                            if (!chosen) view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                            onSelect(value)
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(label, color = ink, fontSize = 14.sp,
                        fontWeight = if (chosen) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1)
                }
            }
        }
    }
}

/** A labelled control: the name on the left, a quiet hint on the right, the control underneath. */
@Composable fun Field(label: String, hint: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = Ink.Text, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
            Text(hint, color = Ink.Text3, fontSize = 12.sp)
        }
        content()
    }
}

/** A whole row that toggles, with the switch as its indicator. */
@Composable fun ToggleRow(title: String, detail: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    val view = LocalView.current
    Row(
        Modifier.fillMaxWidth().clip(Corners.Control)
            .toggleable(checked, role = Role.Switch) {
                view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                onChange(it)
            }
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(title, color = Ink.Text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            Text(detail, color = Ink.Text3, fontSize = 13.sp, lineHeight = 18.sp)
        }
        Switch(checked, onCheckedChange = null, colors = SwitchDefaults.colors(
            checkedThumbColor = Ink.OnAccent, checkedTrackColor = Ink.Accent, checkedBorderColor = Ink.Accent,
            uncheckedThumbColor = Ink.Text3, uncheckedTrackColor = Ink.Surface3, uncheckedBorderColor = Ink.BorderStrong,
        ))
    }
}

enum class Tone { Idle, Ready, Live }

/** The state in two words, with a beacon that breathes while the camera is on air. */
@Composable fun StatusPill(text: String, tone: Tone) {
    val fill by animateColorAsState(when (tone) { Tone.Idle -> Ink.Surface; Tone.Ready -> Ink.AccentSoft; Tone.Live -> Ink.LiveSoft }, tween(Motion.SLOW), label = "pill")
    val edge by animateColorAsState(when (tone) { Tone.Idle -> Ink.Border; Tone.Ready -> Ink.AccentLine; Tone.Live -> Ink.LiveLine }, tween(Motion.SLOW), label = "pill edge")
    val ink by animateColorAsState(when (tone) { Tone.Idle -> Ink.Text2; Tone.Ready -> Ink.Accent; Tone.Live -> Ink.Live }, tween(Motion.SLOW), label = "pill ink")
    Row(
        Modifier.clip(CircleShape).background(fill).border(1.dp, edge, CircleShape)
            .padding(start = 10.dp, end = 14.dp, top = 7.dp, bottom = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Beacon(ink, pulsing = tone == Tone.Live)
        AnimatedContent(text, transitionSpec = {
            fadeIn(tween(Motion.MEDIUM, delayMillis = 80)) togetherWith fadeOut(tween(Motion.QUICK)) using SizeTransform(clip = false)
        }, label = "pill text") {
            Text(it, color = ink, fontSize = 11.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.2.sp)
        }
    }
}

@Composable fun Beacon(color: Color, pulsing: Boolean, size: Dp = 14.dp) {
    Box(Modifier.size(size), contentAlignment = Alignment.Center) {
        if (pulsing && animationsEnabled()) {
            val wave = rememberInfiniteTransition(label = "beacon")
                .animateFloat(0f, 1f, infiniteRepeatable(tween(1600, easing = LinearOutSlowInEasing), RepeatMode.Restart), label = "halo")
            Box(Modifier.fillMaxSize().graphicsLayer {
                val t = wave.value
                scaleX = 0.45f + t * 0.75f; scaleY = scaleX; alpha = (1f - t) * 0.55f
            }.background(color, CircleShape))
        }
        Box(Modifier.size(size / 2).background(color, CircleShape))
    }
}

/** Lens outline: the rear camera's round lens and flash, or the front camera's portrait. */
@Composable fun LensSymbol(modifier: Modifier, color: Color, front: Boolean) {
    Canvas(modifier.clearAndSetSemantics {}) {
        val stroke = Stroke(width = size.width * .06f, cap = StrokeCap.Round, join = StrokeJoin.Round)
        drawRoundRect(color, Offset(size.width * .08f, size.height * .19f), Size(size.width * .84f, size.height * .64f), CornerRadius(size.width * .17f), style = stroke)
        if (front) {
            drawCircle(color, size.width * .10f, Offset(size.width * .5f, size.height * .40f), style = stroke)
            drawArc(color, 180f, 180f, false, Offset(size.width * .31f, size.height * .55f), Size(size.width * .38f, size.height * .25f), style = stroke)
        } else {
            drawCircle(color, size.width * .19f, Offset(size.width * .5f, size.height * .51f), style = stroke)
            drawCircle(color, size.width * .035f, Offset(size.width * .78f, size.height * .34f))
        }
    }
}

@Composable fun CheckGlyph(modifier: Modifier, color: Color) {
    Canvas(modifier.clearAndSetSemantics {}) {
        val mark = Path().apply {
            moveTo(size.width * .24f, size.height * .52f)
            lineTo(size.width * .42f, size.height * .70f)
            lineTo(size.width * .78f, size.height * .32f)
        }
        drawPath(mark, color, style = Stroke(width = size.width * .12f, cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
}

/** Two sliders: the connection options. */
@Composable fun OptionsGlyph(modifier: Modifier, color: Color) {
    Canvas(modifier.clearAndSetSemantics {}) {
        val w = size.width * .075f
        for ((y, knob) in listOf(.34f to .64f, .66f to .36f)) {
            drawLine(color, Offset(size.width * .14f, size.height * y), Offset(size.width * .86f, size.height * y), w, StrokeCap.Round)
            drawCircle(Ink.Surface, size.width * .13f, Offset(size.width * knob, size.height * y))
            drawCircle(color, size.width * .13f, Offset(size.width * knob, size.height * y), style = Stroke(w))
        }
    }
}

@Composable fun ShieldGlyph(modifier: Modifier, color: Color) {
    Canvas(modifier.clearAndSetSemantics {}) {
        val s = Path().apply {
            moveTo(size.width * .5f, size.height * .1f)
            lineTo(size.width * .84f, size.height * .24f)
            cubicTo(size.width * .84f, size.height * .58f, size.width * .7f, size.height * .8f, size.width * .5f, size.height * .92f)
            cubicTo(size.width * .3f, size.height * .8f, size.width * .16f, size.height * .58f, size.width * .16f, size.height * .24f)
            close()
        }
        drawPath(s, color, style = Stroke(width = size.width * .09f, join = StrokeJoin.Round))
    }
}

/** Text that cross-fades and resizes smoothly when it changes, and is read out as it changes. */
@Composable fun LiveText(text: String, color: Color, modifier: Modifier = Modifier, size: Int = 15, announce: Boolean = true) {
    AnimatedContent(text, modifier, transitionSpec = {
        fadeIn(tween(Motion.MEDIUM, delayMillis = 60)) togetherWith fadeOut(tween(Motion.QUICK)) using
            SizeTransform(clip = false) { _, _ -> tween(Motion.MEDIUM, easing = Motion.Emphasized) }
    }, label = "live text") {
        Text(it, color = color, fontSize = size.sp, lineHeight = (size + 7).sp, overflow = TextOverflow.Ellipsis,
            modifier = if (announce) Modifier.semantics { liveRegion = LiveRegionMode.Polite } else Modifier)
    }
}
