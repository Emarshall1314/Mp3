// The Kotlin half lives in `android/`; Tauri adds it to the generated Android project. The shell
// calls the plugin's commands from Rust; the webview only subscribes to its events (the assistant
// button, the wake word, live transcripts), which goes through the plugin's own
// registerListener / removeListener and needs these permissions (granted in the app's
// capabilities). Without them every `addPluginListener` is refused.
const COMMANDS: &[&str] = &["registerListener", "removeListener"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
