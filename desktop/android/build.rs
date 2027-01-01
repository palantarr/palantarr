//! Makes this crate a Tauri plugin with an Android library (`android/`):
//! the app's build includes it in its Gradle project, and its manifest
//! merges into the app's. No commands: nothing here is the page's to call.

fn main() {
    tauri_plugin::Builder::new(&[]).android_path("android").build();
}
