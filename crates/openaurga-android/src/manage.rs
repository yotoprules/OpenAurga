//! The AURGA's own settings, for `Management.kt`.

use openaurga_text::{mark, t};
use jni::objects::{JByteArray, JObject, JValue};
use jni::JNIEnv;
use openaurga_client::firmware::{self, Step};
use openaurga_client::manage::*;
use openaurga_mobile::manage::{installed, progress};
use std::cell::RefCell;
use std::net::IpAddr;
use std::time::Duration;

/// A Bluetooth connection that the Kotlin side holds, an object with the interface `Native.Link`.
pub struct Link<'a, 'b> {
    pub env: JNIEnv<'a>,
    pub object: &'b JObject<'a>,
}

const LOST: &str = mark("the Bluetooth connection was lost");

/// Without this, the next call into Kotlin would end the program.
fn clear<T>(env: &mut JNIEnv, r: jni::errors::Result<T>) -> Option<T> {
    if r.is_err() {
        let _ = env.exception_clear();
    }
    r.ok()
}

fn text(env: &mut JNIEnv, o: JObject) -> Option<String> {
    if o.is_null() { None } else { env.get_string(&o.into()).map(Into::into).ok() }
}

impl Pieces for Link<'_, '_> {
    fn write(&mut self, piece: &[u8]) -> Result<(), String> {
        // Objects in here are only needed for a moment, but an answer can take hundreds of calls.
        let object = self.object;
        let r = self.env.with_local_frame(8, |env| -> jni::errors::Result<Option<String>> {
            let data = env.byte_array_from_slice(piece)?;
            let problem = env.call_method(object, "write", "([B)Ljava/lang/String;", &[(&data).into()])?.l()?;
            Ok(text(env, problem))
        });
        match clear(&mut self.env, r) {
            Some(None) => Ok(()),
            Some(Some(problem)) => Err(problem),
            None => Err(t(LOST).into()),
        }
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let object = self.object;
        let r = self.env.with_local_frame(8, |env| -> jni::errors::Result<Option<Vec<u8>>> {
            let data = env.call_method(object, "next", "(I)[B", &[JValue::Int(wait.as_millis() as i32)])?.l()?;
            if data.is_null() { Ok(None) } else { env.convert_byte_array(JByteArray::from(data)).map(Some) }
        });
        clear(&mut self.env, r).ok_or_else(|| t(LOST).into())
    }
}

/// Installs the newest firmware. `source` is an object with the interface `Native.Firmware`.
pub fn update<'a>(env: &mut JNIEnv<'a>, ip: IpAddr, passcode: &str, source: &JObject<'a>) -> [String; 2] {
    // Both functions below call into Kotlin, but never at the same time.
    let env = RefCell::new(env);
    let fetch = |host: &str, path: &str, _: &mut dyn FnMut(u8)| -> Result<Vec<u8>, String> {
        let mut env = env.borrow_mut();
        let r = env.with_local_frame(8, |env| -> jni::errors::Result<Option<Vec<u8>>> {
            let (host, path) = (env.new_string(host)?, env.new_string(path)?);
            let data = env.call_method(source, "fetch", "(Ljava/lang/String;Ljava/lang/String;)[B", &[(&host).into(), (&path).into()])?.l()?;
            if data.is_null() { Ok(None) } else { env.convert_byte_array(JByteArray::from(data)).map(Some) }
        });
        clear(&mut env, r).flatten().ok_or_else(|| t("AURGA's website didn't answer").into())
    };
    let mut step = |s: Step| {
        let (kind, percent) = progress(s);
        let mut env = env.borrow_mut();
        let r = env.call_method(source, "step", "(II)V", &[JValue::Int(kind), JValue::Int(percent)]);
        clear(&mut env, r);
    };
    installed(firmware::update(ip, passcode, &fetch, &mut step))
}
