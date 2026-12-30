// `compose` is deliberately absent: only Rust may collect a finished photo.
const COMMANDS: &[&str] = &[
    "state",
    "start",
    "flip",
    "shoot",
    "live",
    "discard",
    "check_permissions",
    "request_permissions",
    "register_listener",
    "remove_listener",
];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .build();
}
