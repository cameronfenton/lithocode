# Lithocode mobile

The Rust library handles endpoint validation, request construction, response decoding and conversation state. The Android host invokes it through JNI and uses the Red Panda Material palette, splash mark and launcher icon. Android keeps the bearer token in native storage and passes only its length to Rust. The Java host owns controls, lifecycle, clipboard, image selection, cancellation and HTTPS. The APK contains ARM64, ARMv7, x86 and x86-64 native libraries.

Run the desktop protocol suite with `cargo test --manifest-path mobile/Cargo.toml --locked`. See the [Android build steps](../README.md#build-the-apk) for the NDK and target list. The host-side JNI test exercises actual native calls with Unicode and malformed input. Device tests still need to cover image permissions, live reconnection, cancellation, keyboard changes and upgrades from v0.4.0.

## iOS feasibility

The client protocol has no dependency on Android APIs. The iOS builds exclude JNI. Check Rust types for both ARM64 targets with these commands.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo check --locked --manifest-path mobile/Cargo.toml --target aarch64-apple-ios --target aarch64-apple-ios-sim
```

A native iOS app is feasible. On macOS, build the core as a static library for each target with the matching Xcode SDK, expose the JSON interface to Swift through a C-compatible interface with explicit buffer ownership, and package the slices as an XCFramework. Keep tokens in Keychain. Use URLSession with redirects disabled and request cancellation, SwiftUI for the conversation and PhotosPicker for attachments. Test on a simulator and a signed device over the private network before distributing through TestFlight. There is no iOS app or signed iOS build yet.

The [Rust iOS target guide](https://doc.rust-lang.org/rustc/platform-support/apple-ios.html) lists the SDK and simulator requirements. Apple publishes the [Xcode and macOS compatibility table](https://developer.apple.com/support/xcode/).
