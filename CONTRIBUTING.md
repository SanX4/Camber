# Contributing

Bug reports and pull requests are welcome.

## Reporting a bug

Open an [issue](https://github.com/SanX4/Camber/issues/new/choose) with the Camber version (on the
About page), your Windows version, your phone and Android version, how the PC is connected and the
app you choose Camber Camera in, what you did, and what happened. Leave out pairing codes, network
addresses and anything else you would not want public.

## Changing the code

1. Build as described in the [README](README.md#build-from-source).
2. Make the change, with a test that fails without it.
3. Run the checks. They must pass. None needs a phone.

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python installer/notices.py --check
```

For the Android app, run `gradle :app:testDebugUnitTest :app:assembleInternal` in
`mobile/android`; for Camber Camera, `native/build.ps1`.

Rules that decide a review:

- **Only the phone starts the camera.** Nothing else may start capture or revive a stopped session.
- **Nothing leaves the local network.** No servers, analytics, relays or downloads at run time.
- `camber-core` has no I/O; it holds the rules, and they are tested there.
- The protocol stays compatible with phones already paired, or the change says how it is not.
- Solid colours only in the interface: no gradients.
- New third-party code needs a licence that allows it to ship in Camber's downloads. After changing
  `Cargo.lock`, run `python installer/notices.py` and commit `THIRD-PARTY-LICENSES.txt`.

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) describes the layout and where new features go,
[docs/DESIGN.md](docs/DESIGN.md) how the apps look, and [docs/PROTOCOL.md](docs/PROTOCOL.md) what
the phone and PC say to each other.

Camber is not open source yet (see [LICENSE](LICENSE)). By opening a pull request you agree that
your contribution may be used in Camber under whatever licence the project uses now or later.
