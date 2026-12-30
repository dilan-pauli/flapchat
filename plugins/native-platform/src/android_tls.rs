//! On Android, certificates are checked by the system through Java, so the verifier needs a
//! handle to the app before the first request. Without this every HTTPS call fails.

use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    objects::{JClass, JObject},
};

#[unsafe(no_mangle)]
pub extern "system" fn Java_viewonce_platform_Tls_init<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<ThrowRuntimeExAndDefault>();
}
