//! What the app needs from Android whether or not it's on screen. A push can start the app with no
//! activity, and so without Tauri or its plugins. This goes straight to Kotlin instead.

use std::{path::PathBuf, sync::OnceLock};

use jni::{
    Env, EnvUnowned, JValue, JavaVM,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JObject, JString},
    refs::Global,
};

use crate::{Error, Identity};

type Answer<T> = Result<T, jni::errors::Error>;

/// Kotlin's `Phone`.
static PHONE: OnceLock<(JavaVM, Global<JObject<'static>>)> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_viewonce_platform_Native_init<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
    phone: JObject<'caller>,
) {
    env.with_env(|env| -> Answer<()> {
        // Certificates are checked by the system. Without this every HTTPS call fails.
        rustls_platform_verifier::android::init_with_env(env, context)?;
        let phone = (env.get_java_vm()?, env.new_global_ref(phone)?);
        // Kotlin only calls this once.
        let _ = PHONE.set(phone);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

fn ask<T>(question: impl FnOnce(&mut Env, &JObject) -> Answer<T>) -> Result<T, Error> {
    let (vm, phone) = PHONE.get().ok_or(Error::NotStarted)?;
    vm.attach_current_thread(|env| {
        question(env, phone).or_else(|error| {
            // Says what Kotlin threw, rather than only that it did.
            env.exception_catch()?;
            Err(error)
        })
    })
    .map_err(|error| Error::Android(error.to_string()))
}

fn text(env: &mut Env, value: JObject) -> Answer<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(value)?
        .try_to_string(env)
        .map(Some)
}

pub fn identity() -> Result<Identity, Error> {
    let json = ask(|env, phone| {
        let json = env
            .call_method(
                phone,
                jni_str!("identity"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        text(env, json)
    })?;
    serde_json::from_str(&json.unwrap_or_default()).map_err(|e| Error::Android(e.to_string()))
}

pub fn folder() -> Result<PathBuf, Error> {
    let path = ask(|env, phone| {
        let path = env
            .call_method(
                phone,
                jni_str!("folder"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        text(env, path)
    })?;
    path.map(PathBuf::from).ok_or(Error::NotStarted)
}

pub fn secret(key: &str) -> Result<Option<String>, Error> {
    ask(|env, phone| {
        let key = env.new_string(key)?;
        let value = env
            .call_method(
                phone,
                jni_str!("secret"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                &[JValue::Object(&key)],
            )?
            .l()?;
        text(env, value)
    })
}

pub fn set_secret(key: &str, value: &str) -> Result<(), Error> {
    ask(|env, phone| {
        let (key, value) = (env.new_string(key)?, env.new_string(value)?);
        env.call_method(
            phone,
            jni_str!("setSecret"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&key), JValue::Object(&value)],
        )?
        .v()
    })
}

pub fn remove_secret(key: &str) -> Result<(), Error> {
    ask(|env, phone| {
        let key = env.new_string(key)?;
        env.call_method(
            phone,
            jni_str!("removeSecret"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&key)],
        )?
        .v()
    })
}

pub fn forget_notifications() -> Result<(), Error> {
    ask(|env, phone| {
        env.call_method(phone, jni_str!("forgetNotifications"), jni_sig!("()V"), &[])?
            .v()
    })
}
