use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, Mutex};

use memo_core::math::Formula;
use memo_core::{Changes, Error, ErrorCode, Request, Response, Store, SystemEnvironment, Watch};

mod sync;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MemoError {
    #[error("{message}")]
    Failed { code: ErrorCode, message: String },
}

impl From<Error> for MemoError {
    fn from(error: Error) -> MemoError {
        MemoError::Failed {
            code: error.code(),
            message: error.to_string(),
        }
    }
}

#[derive(uniffi::Object)]
pub struct Memo {
    store: Store,
}

#[uniffi::export(with_foreign)]
pub trait WatchListener: Send + Sync {
    fn on_changes(&self, changes: Changes);
    fn on_error(&self, error: MemoError);
}

#[derive(uniffi::Object)]
pub struct WatchHandle {
    watch: Mutex<Option<Watch>>,
}

#[uniffi::export]
impl WatchHandle {
    pub fn stop(&self) {
        self.watch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }
}

#[uniffi::export]
impl Memo {
    #[uniffi::constructor]
    pub fn open(data_dir: String) -> Result<Arc<Memo>, MemoError> {
        Ok(Arc::new(Memo {
            store: Store::open(data_dir, Box::new(SystemEnvironment))?,
        }))
    }

    pub fn handle(&self, request: Request) -> Result<Response, MemoError> {
        Ok(self.store.handle(request)?)
    }

    pub fn handle_json(&self, request: String) -> String {
        reply_json(&self.store, &request)
    }

    pub fn watch(&self, listener: Arc<dyn WatchListener>) -> Result<Arc<WatchHandle>, MemoError> {
        let watch = self.store.watch(move |changes| match changes {
            Ok(changes) => listener.on_changes(changes),
            Err(error) => listener.on_error(error.into()),
        })?;
        Ok(Arc::new(WatchHandle {
            watch: Mutex::new(Some(watch)),
        }))
    }
}

#[uniffi::export]
pub fn render_formula(latex: String, font_size: f32, scale: f32, color: String) -> Option<Formula> {
    memo_core::math::render(&latex, font_size, scale, &color)
}

fn reply_json(store: &Store, request: &str) -> String {
    to_json(&store.handle_json(request))
}

fn to_json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("protocol values always serialize")
}

pub struct CStore {
    store: Store,
}

pub type CWatchCallback = extern "C" fn(changes_json: *const c_char, user_data: *mut c_void);

pub struct CWatch {
    _watch: Watch,
}

struct UserData(*mut c_void);

unsafe impl Send for UserData {}

fn into_c_string(text: String) -> *mut c_char {
    CString::new(text)
        .unwrap_or_else(|error| {
            let mut bytes = error.into_vec();
            bytes.retain(|&byte| byte != 0);
            CString::new(bytes).expect("NUL bytes were removed")
        })
        .into_raw()
}

/// # Safety
/// `data_dir` must be a valid NUL-terminated UTF-8 string. The result is freed with `memo_close`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_open(data_dir: *const c_char) -> *mut CStore {
    let Ok(path) = (unsafe { CStr::from_ptr(data_dir) }).to_str() else {
        return std::ptr::null_mut();
    };
    match Store::open(path, Box::new(SystemEnvironment)) {
        Ok(store) => Box::into_raw(Box::new(CStore { store })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `store` must come from `memo_open` and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_close(store: *mut CStore) {
    if !store.is_null() {
        drop(unsafe { Box::from_raw(store) });
    }
}

/// # Safety
/// `store` must come from `memo_open`; `request` must be a valid NUL-terminated string. The reply is freed with
/// `memo_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_handle_json(
    store: *const CStore,
    request: *const c_char,
) -> *mut c_char {
    let store = unsafe { &*store };
    let request = unsafe { CStr::from_ptr(request) }.to_string_lossy();
    into_c_string(reply_json(&store.store, &request))
}

/// # Safety
/// `text` must come from this library and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_string_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

/// # Safety
/// `store` must come from `memo_open`. `callback` is called from another thread with one watch event as JSON (see
/// `spec/api.md`, Watching); the string is only valid during the call. Stop with `memo_watch_stop`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_watch(
    store: *const CStore,
    callback: CWatchCallback,
    user_data: *mut c_void,
) -> *mut CWatch {
    let store = unsafe { &*store };
    let user_data = UserData(user_data);
    let watch = store.store.watch(move |changes| {
        let user_data = &user_data;
        let json = match changes {
            Ok(changes) => to_json(&changes),
            Err(error) => to_json(&memo_core::ErrorReply::from(&error)),
        };
        let text = CString::new(json).expect("JSON has no NUL bytes");
        callback(text.as_ptr(), user_data.0);
    });
    match watch {
        Ok(watch) => Box::into_raw(Box::new(CWatch { _watch: watch })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `watch` must come from `memo_watch` and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memo_watch_stop(watch: *mut CWatch) {
    if !watch.is_null() {
        drop(unsafe { Box::from_raw(watch) });
    }
}
