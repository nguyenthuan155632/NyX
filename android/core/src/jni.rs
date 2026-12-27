//! The functions of `dev.nyx.android.link.real.Native`. They only carry strings
//! across; what they do is in [`calls`](crate::calls).

use jni::errors::LogErrorAndDefault;
use jni::objects::{JObject, JString};
use jni::sys::jlong;
use jni::{Env, EnvUnowned};

use crate::calls;

/// Run `work` and give Java the string that it gives, or null for `None`. Null
/// too when Java could not give or take a string.
fn string<'a>(mut env: EnvUnowned<'a>, work: impl FnOnce(&Env) -> jni::errors::Result<Option<String>>) -> JString<'a> {
    env.with_env(|env| match work(env)? {
        Some(text) => env.new_string(text),
        None => Ok(JString::null()),
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_pair<'a>(
    env: EnvUnowned<'a>,
    _this: JObject<'a>,
    addrs: JString<'a>,
    code: JString<'a>,
    device_name: JString<'a>,
    timeout_ms: jlong,
) -> JString<'a> {
    string(env, |env| Ok(Some(calls::pair(&addrs.try_to_string(env)?, &code.try_to_string(env)?, &device_name.try_to_string(env)?, timeout_ms))))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_connect<'a>(
    env: EnvUnowned<'a>,
    _this: JObject<'a>,
    addr: JString<'a>,
    credentials: JString<'a>,
    app_version: JString<'a>,
    timeout_ms: jlong,
) -> JString<'a> {
    string(env, |env| {
        Ok(Some(calls::connect(&addr.try_to_string(env)?, &credentials.try_to_string(env)?, &app_version.try_to_string(env)?, timeout_ms)))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_request<'a>(
    env: EnvUnowned<'a>,
    _this: JObject<'a>,
    handle: jlong,
    request: JString<'a>,
    timeout_ms: jlong,
) -> JString<'a> {
    string(env, |env| Ok(Some(calls::request(handle, &request.try_to_string(env)?, timeout_ms))))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_requestAll<'a>(
    env: EnvUnowned<'a>,
    _this: JObject<'a>,
    handle: jlong,
    requests: JString<'a>,
    timeout_ms: jlong,
) -> JString<'a> {
    string(env, |env| Ok(Some(calls::request_all(handle, &requests.try_to_string(env)?, timeout_ms))))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_nextEvent<'a>(env: EnvUnowned<'a>, _this: JObject<'a>, handle: jlong, timeout_ms: jlong) -> JString<'a> {
    string(env, |_| Ok(calls::next_event(handle, timeout_ms)))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_close<'a>(_env: EnvUnowned<'a>, _this: JObject<'a>, handle: jlong) {
    calls::close(handle);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_nyx_android_link_real_Native_parsePairingLink<'a>(env: EnvUnowned<'a>, _this: JObject<'a>, text: JString<'a>) -> JString<'a> {
    string(env, |env| Ok(Some(calls::parse_pairing_link(&text.try_to_string(env)?))))
}
