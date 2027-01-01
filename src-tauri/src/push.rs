//! What Kotlin's `Native` calls. Any of it can happen with nothing on screen.

use std::time::Duration;

use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    objects::{JClass, JString},
    sys::{jboolean, jint},
};
use snap_core::read_push;

use crate::{live::LIVE, log_to_phone};

type Answer<T> = Result<T, jni::errors::Error>;

/// Returns what there is to say as JSON, or `None` if there was no way to find out.
async fn check(message: String, within: Duration) -> Option<String> {
    const NOTHING: &str = "[]";
    let Some(event) = read_push(message.as_bytes()) else {
        return Some(NOTHING.into());
    };
    let outcome = async {
        match LIVE.open().await? {
            Some(account) => account.check(event.as_deref(), within).await,
            None => Ok(Vec::new()),
        }
    };
    match outcome.await {
        Ok(news) => serde_json::to_string(&news).ok(),
        Err(error) => {
            tracing::warn!(error = error.detail(), "couldn't find out what arrived");
            None
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_viewonce_platform_Native_check<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    message: JString<'caller>,
    seconds: jint,
) -> JString<'caller> {
    log_to_phone();
    let message = env
        .with_env(|env| -> Answer<String> { message.try_to_string(env) })
        .resolve::<ThrowRuntimeExAndDefault>();
    let within = Duration::from_secs(seconds.unsigned_abs().into());
    // On a thread of its own, so that a panic ends there rather than taking the app down.
    let checking = tauri::async_runtime::spawn(check(message, within));
    let news = tauri::async_runtime::block_on(checking).ok().flatten();
    env.with_env(|env| -> Answer<JString> {
        match news {
            Some(news) => env.new_string(news),
            None => Ok(JString::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_viewonce_platform_Native_setEndpoint<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    url: JString<'caller>,
) {
    log_to_phone();
    let url = env
        .with_env(|env| -> Answer<Option<String>> {
            if url.is_null() {
                return Ok(None);
            }
            url.try_to_string(env).map(Some)
        })
        .resolve::<ThrowRuntimeExAndDefault>();
    tauri::async_runtime::spawn(async move {
        let outcome = async {
            match LIVE.open().await? {
                Some(account) => account.set_endpoint(url).await,
                None => Ok(()),
            }
        };
        if let Err(error) = outcome.await {
            tracing::error!(
                error = error.detail(),
                "notifications won't reach this phone"
            );
        }
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_viewonce_platform_Native_setVisible<'caller>(
    _env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    visible: jboolean,
) {
    LIVE.set_visible(visible);
}
