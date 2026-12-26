package camera.camber

import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ripple
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@OptIn(ExperimentalMaterial3Api::class)
@Composable fun CamberScreen(status: String, sharing: Boolean, connected: Boolean, paused: Boolean,
    working: Boolean, pcName: String?, gestures: Boolean, front: Boolean, switching: Boolean, cameras: Set<Boolean>,
    gestureFeedback: String, practicing: Boolean, enhancement: String, videoStatus: String, requestedHeight: Int,
    onQuality: (Int) -> Unit, onEnhancement: (String) -> Unit, onPractice: () -> Unit,
    onCamera: (Boolean) -> Unit, onGestures: (Boolean) -> Unit, onStart: () -> Unit, onPause: () -> Unit,
    onStop: () -> Unit, onScan: () -> Unit, onReconnect: () -> Unit, onForget: () -> Unit) {
    var options by remember { mutableStateOf(false) }
    var confirmForget by remember { mutableStateOf(false) }
    val title = when {
        practicing -> "Find your expression."
        sharing -> "You're live."
        working -> "Connecting…"
        !connected -> "Your phone.\nA better camera."
        paused -> "Take your time."
        else -> "Ready when you are."
    }
    val tone = when { sharing -> Tone.Live; connected || practicing -> Tone.Ready; else -> Tone.Idle }
    val badge = when {
        practicing -> "PRACTICE · CAMERA ON"
        sharing -> "ON AIR"
        connected -> "PC CONNECTED"
        else -> "CAMERA OFF"
    }

    Box(Modifier.fillMaxSize().background(Ink.Background)) {
        Column(
            Modifier.align(Alignment.TopCenter).widthIn(max = 560.dp).fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 20.dp).padding(top = 8.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            // Brand and the one way into connection options.
            Row(Modifier.fillMaxWidth().reveal(0), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.camber_mark), null, tint = Ink.Accent, modifier = Modifier.size(26.dp))
                Spacer(Modifier.width(10.dp))
                Text("Camber", color = Ink.Text, fontSize = 20.sp, fontWeight = FontWeight.SemiBold,
                    letterSpacing = (-0.3).sp, modifier = Modifier.weight(1f))
                RoundButton("Connection options", { options = true }) {
                    OptionsGlyph(Modifier.size(20.dp), Ink.Text2)
                }
            }

            // What is happening, in two words and then one sentence.
            Column(Modifier.reveal(1).padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                StatusPill(badge, tone)
                AnimatedContent(title, transitionSpec = {
                    (fadeIn(tween(Motion.SLOW, delayMillis = 60, easing = Motion.Emphasized)) +
                        slideInVertically(tween(Motion.SLOW, easing = Motion.Emphasized)) { it / 5 }) togetherWith
                        (fadeOut(tween(Motion.QUICK)) + slideOutVertically(tween(Motion.MEDIUM)) { -it / 8 }) using
                        SizeTransform(clip = false) { _, _ -> tween(Motion.SLOW, easing = Motion.Emphasized) }
                }, label = "headline") {
                    Text(it, color = Ink.Text, fontSize = 32.sp, lineHeight = 38.sp, fontWeight = FontWeight.Medium,
                        letterSpacing = (-0.8).sp, modifier = Modifier.semantics { heading() })
                }
            }

            ConnectionPanel(Modifier.reveal(2), status, sharing, connected, paused, working, pcName, front,
                onPrimary = if (!connected) { if (pcName == null) onScan else onReconnect } else if (sharing) onPause else onStart,
                onStop = onStop)

            // Lens choice.
            Column(Modifier.reveal(3), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Overline("Camera", Modifier.weight(1f))
                    AnimatedContent(if (switching) "Switching…" else if (front) "Front" else "Rear", transitionSpec = {
                        fadeIn(tween(Motion.MEDIUM)) togetherWith fadeOut(tween(Motion.QUICK))
                    }, label = "lens label") { Text(it, color = Ink.Accent, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
                }
                Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).selectableGroup(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    LensTile("Rear", "The world in view", false, !front, switching, false in cameras, onCamera, Modifier.weight(1f))
                    LensTile("Front", "You, in focus", true, front, switching, true in cameras, onCamera, Modifier.weight(1f))
                }
                Text(if (sharing) "Switch lenses without leaving your call." else "The camera opens only when you start sharing.",
                    color = Ink.Text3, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(horizontal = 4.dp))
            }

            Panel(Modifier.reveal(4), gap = 20.dp) {
                Overline("Video")
                Field("Resolution", "30 fps") {
                    Segmented(listOf(720 to "720p", 1080 to "1080p"), requestedHeight, onQuality, enabled = sharing && !switching)
                }
                Field("Image", "Processed on your PC") {
                    Segmented(listOf("original" to "Original", "natural" to "Natural", "lowLight" to "Low light"),
                        enhancement, onEnhancement, enabled = connected)
                }
                LiveText(if (connected) videoStatus else "Connect a PC to choose an image preset.", Ink.Text3, size = 13)
            }

            Panel(Modifier.reveal(5)) {
                Overline("Reactions")
                ToggleRow("Hand reactions", "Hold a pose briefly to send a reaction. Turn reactions on in Camber on Windows too.",
                    gestures, onGestures)
                Hairline()
                CamberButton(if (practicing) "Finish practice" else "Practice gestures", onPractice, Modifier.fillMaxWidth(),
                    kind = ButtonKind.Secondary, enabled = !sharing && !working)
                AnimatedVisibility(practicing || (sharing && gestures),
                    enter = fadeIn(tween(Motion.MEDIUM)) + expandVertically(tween(Motion.MEDIUM, easing = Motion.Emphasized)),
                    exit = fadeOut(tween(Motion.QUICK)) + shrinkVertically(tween(Motion.MEDIUM))) {
                    LiveText(gestureFeedback, Ink.Text2, size = 14)
                }
            }

            Row(Modifier.fillMaxWidth().reveal(6).padding(top = 4.dp), horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically) {
                ShieldGlyph(Modifier.size(14.dp), Ink.Text3)
                Spacer(Modifier.width(8.dp))
                Text("Camera only. No microphone, recording or cloud video.", color = Ink.Text3, fontSize = 12.sp,
                    textAlign = TextAlign.Center)
            }
        }
    }

    if (options) ModalBottomSheet(onDismissRequest = { options = false }, containerColor = Ink.Surface, contentColor = Ink.Text,
        scrimColor = Color.Black.copy(alpha = .6f), shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        dragHandle = { BottomSheetDefaults.DragHandle(color = Ink.BorderStrong) }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Overline("Connection")
            Text(pcName ?: "No PC paired yet", color = Ink.Text, fontSize = 22.sp, fontWeight = FontWeight.SemiBold,
                letterSpacing = (-0.2).sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (pcName == null) "Open Camber on Windows and scan the code on its Connect page."
                else if (connected) "Connected over your local network." else "Paired. Reconnect, or scan a new code to pair again.",
                color = Ink.Text2, fontSize = 15.sp, lineHeight = 22.sp)
            Spacer(Modifier.height(4.dp))
            CamberButton("Scan a pairing code", { options = false; onScan() }, Modifier.fillMaxWidth(),
                kind = if (pcName == null) ButtonKind.Primary else ButtonKind.Secondary)
            if (pcName != null) {
                CamberButton("Reconnect", { options = false; onReconnect() }, Modifier.fillMaxWidth(),
                    kind = ButtonKind.Secondary, enabled = !working && !connected)
                CamberButton("Forget this PC", { confirmForget = true }, Modifier.fillMaxWidth(), kind = ButtonKind.Danger)
            }
            Hairline()
            Text("In your meeting app, choose Camber Camera. Keep both devices on the same private Wi-Fi.",
                color = Ink.Text3, fontSize = 13.sp, lineHeight = 18.sp)
        }
    }
    if (confirmForget) AlertDialog(onDismissRequest = { confirmForget = false }, containerColor = Ink.Surface2,
        titleContentColor = Ink.Text, textContentColor = Ink.Text2, shape = Corners.Panel,
        title = { Text("Forget this PC?") },
        text = { Text("You'll need to scan a new code to connect again.") },
        confirmButton = { TextButton(onClick = { confirmForget = false; options = false; onForget() }) { Text("Forget", color = Ink.Danger) } },
        dismissButton = { TextButton(onClick = { confirmForget = false }) { Text("Keep", color = Ink.Text) } })
}

/** The PC, the state of the link, and the one action that moves it forward. */
@Composable private fun ConnectionPanel(modifier: Modifier, status: String, sharing: Boolean, connected: Boolean,
    paused: Boolean, working: Boolean, pcName: String?, front: Boolean, onPrimary: () -> Unit, onStop: () -> Unit) {
    val ring by animateColorAsState(if (sharing) Ink.LiveLine else Ink.Border, tween(Motion.SLOW), label = "disc ring")
    val lens by animateColorAsState(if (sharing) Ink.Live else if (connected) Ink.Accent else Ink.Text2, tween(Motion.SLOW), label = "disc lens")
    Panel(modifier, edge = if (sharing) Ink.LiveLine else Ink.Border, gap = 18.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(52.dp).clip(CircleShape).background(Ink.Surface2).border(1.dp, ring, CircleShape),
                contentAlignment = Alignment.Center) {
                AnimatedContent(front, transitionSpec = {
                    (fadeIn(tween(Motion.MEDIUM)) + scaleIn(spring(0.7f, Spring.StiffnessMediumLow), 0.8f)) togetherWith fadeOut(tween(Motion.QUICK))
                }, label = "disc lens") { LensSymbol(Modifier.size(26.dp), lens, it) }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(pcName ?: "No PC paired yet", color = Ink.Text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                LiveText(when {
                    sharing -> "Sharing your camera"
                    connected -> "Connected on your network"
                    pcName != null -> "Paired · not connected"
                    else -> "Pair once with a QR code"
                }, Ink.Text3, size = 13, announce = false)
            }
        }
        LiveText(status, Ink.Text2)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            CamberButton(when {
                working -> "Connecting"
                !connected -> if (pcName == null) "Connect a PC" else "Reconnect"
                sharing -> "Pause camera"
                paused -> "Resume sharing"
                else -> "Start sharing"
            }, onPrimary, Modifier.fillMaxWidth(), loading = working)
            AnimatedVisibility(sharing || paused,
                enter = fadeIn(tween(Motion.MEDIUM, delayMillis = 80)) + expandVertically(tween(Motion.MEDIUM, easing = Motion.Emphasized)),
                exit = fadeOut(tween(Motion.QUICK)) + shrinkVertically(tween(Motion.MEDIUM, easing = Motion.Emphasized))) {
                CamberButton("Stop sharing", onStop, Modifier.fillMaxWidth(), kind = ButtonKind.Danger)
            }
        }
    }
}

@Composable private fun LensTile(title: String, subtitle: String, front: Boolean, selected: Boolean,
    switching: Boolean, available: Boolean, onCamera: (Boolean) -> Unit, modifier: Modifier) {
    val view = LocalView.current
    val interaction = remember { MutableInteractionSource() }
    val enabled = available && !switching
    val fill by animateColorAsState(if (selected) Ink.AccentSoft else Ink.Surface, tween(Motion.MEDIUM), label = "lens fill")
    val edge by animateColorAsState(if (selected) Ink.AccentLine else Ink.Border, tween(Motion.MEDIUM), label = "lens edge")
    val ink by animateColorAsState(if (selected) Ink.Accent else Ink.Text2, tween(Motion.MEDIUM), label = "lens ink")
    Column(
        modifier.fillMaxHeight().alpha(if (available) 1f else .5f).pressScale(interaction, enabled)
            .clip(Corners.Tile).background(fill).border(1.dp, edge, Corners.Tile)
            .selectable(selected, interaction, ripple(color = Ink.Accent), enabled = enabled, role = Role.RadioButton) {
                if (!selected) view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                onCamera(front)
            }
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(Modifier.fillMaxWidth().height(28.dp), verticalAlignment = Alignment.CenterVertically) {
            LensSymbol(Modifier.size(28.dp), ink, front)
            Spacer(Modifier.weight(1f))
            AnimatedVisibility(selected,
                enter = fadeIn(tween(Motion.QUICK)) + scaleIn(spring(0.5f, Spring.StiffnessMedium), 0.4f),
                exit = fadeOut(tween(Motion.QUICK)) + scaleOut(tween(Motion.QUICK), 0.6f)) {
                Box(Modifier.size(22.dp).background(Ink.Accent, CircleShape), contentAlignment = Alignment.Center) {
                    CheckGlyph(Modifier.size(14.dp), Ink.OnAccent)
                }
            }
        }
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, color = Ink.Text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            Text(if (!available) "Unavailable" else subtitle, color = Ink.Text3, fontSize = 13.sp)
        }
    }
}
