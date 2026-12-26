# Camber guide

Everything Camber does, page by page. For the short version, see the [README](../README.md).

## Set up

### On Windows

1. Run `Camber-Setup-<version>.exe`. Windows asks for administrator access once: Setup installs Camber
   Camera and two firewall rules that let phones on **Private** networks reach Camber.
2. Choose the folder (the default is `C:\Program Files\Camber`) and, if you like, a desktop shortcut
   and starting Camber in the tray when you sign in. Both apply to every account on the PC. Starting
   at sign-in never starts the camera.
3. Choose **Open Camber** on the last page.

Setup refuses to update while Camber is sharing on any account, rather than cut a call off. Your
paired phones and settings are kept across updates and uninstalls.

### On the phone

Install `Camber-<version>-android.apk` (Android 10 or later). Android may ask you to allow
installing apps from the browser or file manager you opened it with. Camber asks for the camera only;
it never asks for the microphone.

### The network

Put the phone on the same Wi-Fi as the PC. The PC can use that Wi-Fi or a cable to the same router.

- **Windows must call the network Private.** If it says Public, Camber shows a warning on the
  Connect page. Open **Settings › Network & internet**, choose the network, and set **Network profile
  type** to **Private**. Do this only for a network you trust: your home or your office.
- **Guest Wi-Fi often keeps devices apart** ("client isolation"), so the phone cannot see the PC
  even on the same network name.
- **A VPN** on either device can hide the local network. Allow local network access in its settings,
  or switch it off while you use Camber.

Never turn the Windows firewall off or forward Camber's port on your router to make it work.

## Pair once

1. On the PC, open **Connect**. If the PC has more than one network, pick the one your phone is on:
   a phone on `192.168.1.x` usually reaches the PC's `192.168.1.x` address.
2. On the phone, open Camber and tap **Add a PC**, then scan the code.
3. The phone shows **PC CONNECTED**. Pairing does not start the camera.

A code works once and only for two minutes; **New code** makes another. Keep it private: anyone who
scans it in time can pair. From then on the phone finds the PC on its own whenever Camber is open on
both.

## Share your camera

1. On the phone, choose the front or rear camera and tap **Start**. That tap is the only thing that
   ever starts the camera.
2. In your video app, choose **Camber Camera** as the camera. Keep your usual microphone: Camber
   sends no sound.
3. The PC's **Camera** page shows the picture, the resolution, frame rate and how long each frame
   takes.

Keep Camber open on the phone while you share. Leaving the app, locking the phone or a call coming
in pauses the camera; tap **Start** to carry on. The phone can lie on its side or stand up: the
picture turns itself, even with auto-rotate off.

**Pause** keeps the session and stops the picture. **Stop sharing**, on either device, ends it.
Locking Windows, signing out or putting the PC to sleep also stops it, and the phone says why.

## Picture

On the PC's **Settings** page, or on the phone while connected:

| Setting | What it does |
| --- | --- |
| **Original** | The phone's picture, untouched. |
| **Natural** | Gently less noise and crisper detail. |
| **Low light** | More noise reduction, and dark areas lifted. |
| **Resolution** | 720p or 1080p at most. Camber lowers it by itself when the Wi-Fi, the phone or its temperature cannot keep up; apps always get the same size. |
| **Mirror outgoing video** | Flips what other people see. Text on paper reads backwards to them. |
| **Mirror this preview** | Flips only your own preview on the PC, like a mirror. |

The presets run on the PC. If one would slow the video down, Camber steps back to a lighter one and
says so.

## Reactions

Turn on **Animated reactions** on the PC's **Reactions** page. Click a reaction there, or, with
**Hand gestures** on, hold a pose to the phone's camera for about a second:

| Pose | Reaction |
| --- | --- |
| One thumb up | Thumbs up |
| One thumb down | Thumbs down |
| One peace sign | Balloons |
| Two peace signs | Confetti |
| Two thumbs up | Fireworks |
| Two thumbs down | Rain |
| Two hands making a heart: index fingertips together, thumbs touching below | Hearts |
| Two "rock on" hands: index and little finger up | Lasers |

Reactions are drawn into the video, so everyone in the call sees them in any app. One plays at a
time, at most one every four seconds. **Reduce motion** shows them standing still instead of moving. The phone works
out the pose itself and sends only the reaction's name: no pictures of your hands leave it.
**Try gestures** on the phone lets you practise without sending anything.

## Devices

The **Devices** page lists the phones that may connect. **Remove**, then **Remove pairing**, signs one out at once; it has to
scan a new code to come back. On the phone, **Forget this PC** does the same from its side.

## The tray

Closing the window keeps Camber ready in the tray, so your phone can connect. The tray icon shows a
coral dot while the camera is live. **Quit Camber** in its menu stops sharing and exits.

## When something is wrong

| What you see | What to do |
| --- | --- |
| The phone times out connecting | Check the network is Private on the PC, both devices are on the same network, and no VPN or guest Wi-Fi is in between. |
| "Another phone is connected to your PC" | Only one phone at a time. Stop sharing on the other phone. |
| "PC identity changed. Pair again." | The PC's identity was reset (for example a new Windows account). Scan a new code. |
| The video app shows no Camber Camera | Reinstall Camber with Setup, then restart the video app. |
| The video app shows a black picture | Camber is not sending: start sharing on the phone. After one second without video the camera shows black rather than a frozen frame. |
| "Camber Camera needs attention" | Windows could not create the camera for your account. Restart Camber; if it stays, reinstall. |

## Uninstall

Use **Settings › Apps › Installed apps › Camber Camera › Uninstall**. It removes the program, the
camera and the firewall rules. Your pairings and settings stay in `%LOCALAPPDATA%\Camber`; delete
that folder to remove them too.
