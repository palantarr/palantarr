//! What the WebView asks of a certificate it refused
//! (`Certificates.kt`): the app's answer, over JNI.

use std::sync::OnceLock;

use jni::{
    EnvUnowned,
    errors::{LogErrorAndDefault, Result},
    objects::{JByteArray, JClass, JString},
    sys::jboolean,
};

/// Whether `host` may show this certificate, as DER.
type Takes = Box<dyn Fn(&str, &[u8]) -> bool + Send + Sync>;

static TAKES: OnceLock<Takes> = OnceLock::new();

/// Has the WebView ask `takes`, the first given; refused until there's one.
pub fn certificates(takes: Takes) {
    if TAKES.set(takes).is_err() {
        tracing::error!("the WebView asks another of certificates already");
    }
}

/// `Certificates.takes(host, leaf)`, from Kotlin. What can't be read is refused.
// SAFETY: the one function of this name, as JNI looks for it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_palantarr_android_Certificates_takes<'l>(
    mut env: EnvUnowned<'l>,
    _: JClass<'l>,
    host: JString<'l>,
    leaf: JByteArray<'l>,
) -> jboolean {
    let taken = env.with_env(|env| -> Result<jboolean> {
        let (host, leaf) = (host.try_to_string(env)?, env.convert_byte_array(&leaf)?);
        Ok(TAKES.get().is_some_and(|takes| takes(&host, &leaf)))
    });
    taken.resolve::<LogErrorAndDefault>()
}
