// Secrets, sign-in return links and the browser are deliberately absent: they are Rust-only.
const COMMANDS: &[&str] = &[
    "insets",
    "share",
    "copy",
    "open_app_settings",
    "leave",
    "register_listener",
    "remove_listener",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
