# Platforms

| Platform | Minimum | Vulkan | Windowing | Package |
|---|---|---|---|---|
| Windows | 10, x86-64 | driver loader (`vulkan-1.dll`) | SDL3, static | zip with `koebi.exe` |
| Linux | glibc distro, X11 or Wayland, x86-64 | system loader (`libvulkan.so.1`) | SDL3, static | tar.gz |
| macOS | 11, Apple silicon or Intel | MoltenVK (bundled) | SDL3, static | `Koebi.app` (universal) |
| Android | 8.0 (API 26), arm64 and x86-64 | system loader | SDL3 (`libSDL3.so`) + `KoebiActivity` | APK |
| iOS | 15.0, arm64 | MoltenVK (static) | SDL3, static | `Koebi.app` |

## Desktop

```sh
cargo run -p koebi                          # debug build, validation on when available
cargo run -p koebi --release -- --frames 600 --present-mode mailbox
cargo xtask package                         # release archive for the host in target/dist/
cargo xtask package --universal             # macOS: arm64 + x86-64 Koebi.app
```

Command-line options: `--frames <N>` renders N frames and exits, `--present-mode
fifo|mailbox|immediate` selects pacing, `--help`, `--version`.

macOS packaging needs `VULKAN_SDK` (MoltenVK is copied into `Koebi.app/Contents/Frameworks`).

## Documents in the system

Each system learns that `.koebi` files are Koebi's documents ([ADR 0031](../adr/0031-koebi-document-file.md)):
file managers show them with Koebi's document icon (a page bearing the logo) and open them in
Koebi.

- **Linux** (`platform/linux/`):
  - `koebi.desktop`, the launcher, with `MimeType=application/x-koebi;`;
  - `koebi.xml`, the type for shared-mime-info: the `*.koebi` glob, and the `KOEBI` signature
    every file starts with;
  - `koebi.thumbnailer`, which file managers run for previews: `koebi --thumbnail %i %o %s`;
  - the icons of the application and of its documents in the `hicolor` theme.

  The archive of `cargo xtask package` holds them under `share/`, for a package to install.
  `cargo xtask install-desktop [--release]` builds Koebi and installs them for the current user
  (`$XDG_DATA_HOME`, `~/.local/share` by default), their commands pointing at the binary just
  built, then rebuilds the caches of the types, launchers and icons when their tools are there.
  GNOME runs thumbnailers in a sandbox that may not see a binary under the home directory; a
  system install draws the previews there.
- **macOS:** `Info.plist` exports the type `com.kolosta.koebi.document` (extension `koebi`,
  conforming to `public.data` and `public.content`) and declares Koebi its owner and editor,
  with `KoebiDocument.icns`. The Finder sends the files it opens with Koebi as drop events.
- **iOS:** the same declarations; the system draws the document icon from the app's.
- **Android:** two intent filters of `KoebiActivity` take `VIEW` intents, by the
  `application/x-koebi` type and by the `.koebi` extension. SDL gives the intent's path; a
  `content://` URI, which most file managers send, has no path that the file system can read
  yet, so such a file fails to open with a message.
- **Windows:** Koebi registers the type for the user at each launch, under
  `HKEY_CURRENT_USER\Software\Classes`, with no administrator rights
  (`koebi_platform::register_document_type`):
  - `.koebi`: the ProgID `Kolosta.Koebi.Document`, the `Content Type` `application/x-koebi`,
    and the ProgID under `OpenWithProgids`, so that *Open with* lists Koebi even when another
    application is the default;
  - `Kolosta.Koebi.Document`: the type's name in the interface's language, its icon
    (`DefaultIcon`: the executable's second icon group, which `apps/koebi/build.rs` embeds
    from `platform/windows/koebi-document.ico`), and `shell\open\command`,
    `"<koebi.exe>" "%1"`.

  Only the values that differ are written, and Explorer is told when one did: the executable
  that ran last opens the documents. Settings › General › *Open .koebi documents with Koebi*
  turned off removes these keys, and leaves what other applications wrote; the choice is kept
  in `files.txt`. A scratch data directory (`--data-dir`) or an automated run (`--frames`)
  leaves the registry alone, and so do the tests: those of the registration work on a private
  hive loaded from a scratch file (`RegLoadAppKeyW`).

  **Thumbnails:** Explorer draws them with `koebi_thumbnails.dll` (`crates/koebi-thumbnails`),
  a COM in-process server, which Koebi registers when the DLL is beside its executable:
  `CLSID\{8B54E760-531A-4E5B-87A1-D0F6D18DDB26}\InprocServer32` names the DLL (apartment
  threading), and `.koebi\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}` names that class.
  Explorer loads it in its isolated thumbnail process and hands it each file as a stream: the
  provider reads the header, the section table and `PREV` (`koebi_doc::file::read_preview_from`),
  then draws the preview shrunk to the size asked into a 32-bit DIB section with alpha. Without
  a preview, or for a damaged file, Explorer shows the document icon. The Windows archive of
  `cargo xtask package` holds the DLL; in a build tree, `cargo build -p koebi-thumbnails` puts it
  beside `target/<profile>/koebi.exe`. Explorer keeps a DLL it loaded for a while: rebuilding it
  may fail until the thumbnail process exits.

Wherever it comes from (dropped on a window, or sent by the system), the first `.koebi` file of a
drop opens in the main window, after the question about the current document's changes.
`apps/koebi/src/app_icon.rs` draws every icon file from the SVG sources of `koebi-icons`
(`KOEBI_BLESS=1 cargo test -p koebi app_icon` writes them again).

## Android

Requirements: Android SDK and NDK (Android Studio or command-line tools), JDK 17, the Rust
targets and cargo-ndk.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --locked
export ANDROID_HOME=~/Android/Sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/<version>
cargo xtask android                 # debug APK for arm64-v8a and x86_64
cargo xtask android --release       # release APK
adb install -r platform/android/app/build/outputs/apk/debug/app-debug.apk
```

How it fits together:

- `cargo xtask android` builds `libkoebi.so` (the `koebi` library as a `cdylib`) and
  `libSDL3.so` per ABI with cargo-ndk, copies them into `app/src/main/jniLibs/`, copies SDL's
  Java glue from the locked `sdl3-src` crate, then runs Gradle.
- SDL is compiled by CMake through `platform/android/cmake/android.toolchain.cmake`, which
  fixes the processor names `sdl3-sys` passes and delegates to the NDK. xtask selects it with
  `TARGET_CMAKE_TOOLCHAIN_FILE`; set that variable yourself when you run `cargo ndk` directly.
- On Windows, install [Ninja](https://ninja-build.org): xtask sets `CMAKE_GENERATOR=Ninja`,
  because CMake's default Visual Studio generator cannot target Android.
- `KoebiActivity` extends `SDLActivity`, loads `SDL3` then `koebi`, and SDL calls the exported
  `SDL_main`, which runs the same `App` as on desktop.
- Arguments can be passed with an intent extra. adb hands the whole command line to the
  device's shell, so quote the value twice:
  `adb shell am start -n io.github.kolosta.koebi/.KoebiActivity --es koebi.args "'--frames 120'"`.
- Logs go to logcat with the tag `koebi`: `adb logcat -s koebi`.
- The app drops its swapchain and surface when it goes to the background and recreates them
  when it returns.
- Release signing reads `KOEBI_ANDROID_KEYSTORE`, `KOEBI_ANDROID_KEYSTORE_PASSWORD`,
  `KOEBI_ANDROID_KEY_ALIAS` and `KOEBI_ANDROID_KEY_PASSWORD`; without them the debug key signs.

The Gradle project in `platform/android/` can be opened in Android Studio after one
`cargo xtask android` run.

## iOS

Requirements: macOS with Xcode, the Rust targets, and a static `MoltenVK.xcframework` with
simulator slices. The Vulkan SDK's iOS component only has device slices, so use the MoltenVK
release pinned in `.github/moltenvk-version`:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
version="$(cat .github/moltenvk-version)"
mkdir -p ~/moltenvk && cd ~/moltenvk
curl -fLO "https://github.com/KhronosGroup/MoltenVK/releases/download/v$version/MoltenVK-all.tar"
tar -xf MoltenVK-all.tar MoltenVK/MoltenVK/static/MoltenVK.xcframework
export KOEBI_MOLTENVK_XCFRAMEWORK=~/moltenvk/MoltenVK/MoltenVK/static/MoltenVK.xcframework
cd -
cargo xtask ios --run               # simulator build, install and launch (120 frames)
cargo xtask ios --release --device  # device build, ad-hoc signed
```

- `crates/koebi-gpu/build.rs` links MoltenVK statically from `KOEBI_MOLTENVK_XCFRAMEWORK`
  (falling back to the Vulkan SDK's iOS component for device builds).
- `cargo xtask ios` wraps the binary in `Koebi.app` with `platform/ios/Info.plist` and signs it
  ad hoc.
- To run on a device, sign the bundle with your development identity and an embedded
  provisioning profile (`codesign --sign "Apple Development: ..."`), or create an Xcode
  project that embeds the built binary. An Xcode project generator is planned.
- Tests run inside the simulator: `CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUNNER` points to
  `.github/scripts/ios-simulator-runner.sh`, which uses `xcrun simctl spawn`.

## Platform differences to keep in mind

- **Surface loss**: Android destroys the native window in the background; any platform may
  report `SurfaceLost`. The app recreates the presenter.
- **Pre-rotation**: Android may report a transformed surface; the presenter uses the identity
  transform for now, which costs a compositor rotation on some devices.
- **Portability subset**: MoltenVK forbids some features (for example triangle fans); the
  device enables `VK_KHR_portability_subset` automatically.
- **iOS simulator GPU**: it has no base instance (draws start at instance zero, at a vertex
  buffer offset), and MoltenVK's Metal argument buffers fail there, so the instance turns them
  off through `VK_EXT_layer_settings` on simulator builds (`cfg(ios_simulator)`). The smoke
  test runs with Metal API validation (`MTL_DEBUG_LAYER=1`), which reports such misuse instead
  of a silent crash.
- **High DPI**: windows are created with high pixel density; the scale factor comes from SDL
  and is applied on the GPU.
- **Pointer lock**: `AppContext::lock_pointer` puts the window in SDL's relative mouse mode:
  the cursor disappears and stays put, and motion events keep reporting relative motion
  (`Event::MouseMotion::delta`), scaled like the system's pointer
  (`SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE`), which is what drags of number fields follow. The
  interface asks for it each frame (`Ui::lock_pointer`); the application locks the pointer,
  stops moving the interface's pointer position meanwhile, and on release warps the cursor
  back where the interface says (`AppContext::warp_pointer`). Touch screens have no cursor to
  lock; the relative motion of the finger still comes.
- **Text input**: `AppContext::start_text_input` turns on text events (`Event::TextInput`,
  in chunks of at most 32 bytes so that events stay copyable) and shows the on-screen
  keyboard on Android and iOS; the area given (`set_text_input_area`) places input method
  windows. Input methods draw their own composition and candidate windows. The interface asks
  for text input while a field edits (`Ui::text_input`) and reads the typed text from
  `Input::text`.
- **Clipboard**: `AppContext::clipboard_text` and `set_clipboard_text` (plain text). The
  interface asks through its state: after each frame the application copies
  `UiState::copied_text` and answers `UiState::paste_requested` with
  `UiState::set_pasted_text`.
