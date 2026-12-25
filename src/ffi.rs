//! C API (feature "c-api"); include/spendparse.h declares it. Strings are UTF-8, results are JSON.
#![allow(unsafe_code)]

use alloc::boxed::Box;
use alloc::ffi::CString;
use core::ffi::{CStr, c_char};
use core::ptr;

use crate::{Date, Parser};

unsafe fn bytes<'a>(p: *const u8, n: usize) -> Option<&'a [u8]> {
    if p.is_null() { None } else { Some(unsafe { core::slice::from_raw_parts(p, n) }) }
}

unsafe fn text<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() { None } else { unsafe { CStr::from_ptr(s) }.to_str().ok() }
}

/// Loads a model file. NULL on error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_new(model: *const u8, model_len: usize) -> *mut Parser {
    let Some(m) = (unsafe { bytes(model, model_len) }) else {
        return ptr::null_mut();
    };
    match Parser::load(m) {
        Ok(p) => Box::into_raw(Box::new(p)),
        Err(_) => ptr::null_mut(),
    }
}

/// The format of the model files this library reads.
#[unsafe(no_mangle)]
pub extern "C" fn spendparse_format() -> u32 {
    crate::model::FORMAT
}

/// The version of the loaded model, like "ru-1" (free it with spendparse_string_free).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_version(p: *const Parser) -> *mut c_char {
    let Some(p) = (unsafe { p.as_ref() }) else {
        return ptr::null_mut();
    };
    CString::new(p.version()).map_or(ptr::null_mut(), CString::into_raw)
}

/// The currency of an amount said without one: "UAH", "USD", "EUR" or "GBP". 1 if set, 0 for any other.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_set_default_currency(p: *mut Parser, code: *const c_char) -> i32 {
    match (unsafe { p.as_mut() }, unsafe { text(code) }) {
        (Some(p), Some(c)) => p.set_default_currency(c) as i32,
        _ => 0,
    }
}

/// Parses one phrase; today is "YYYY-MM-DD". Returns JSON (free it with spendparse_string_free), NULL on bad input.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_parse(
    p: *const Parser,
    phrase: *const c_char,
    today: *const c_char,
) -> *mut c_char {
    let (Some(p), Some(t), Some(d)) = (unsafe { p.as_ref() }, unsafe { text(phrase) }, unsafe { text(today) }) else {
        return ptr::null_mut();
    };
    let Some(d) = Date::parse(d) else {
        return ptr::null_mut();
    };
    match CString::new(p.parse(t, d).to_json(p, false)) {
        Ok(s) => s.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

/// Adds a labelled example (a confirmed expense, or an example of a new category). 1 if added.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_add_example(p: *mut Parser, phrase: *const c_char, label: *const c_char) -> i32 {
    let (Some(p), Some(t), Some(l)) = (unsafe { p.as_mut() }, unsafe { text(phrase) }, unsafe { text(label) }) else {
        return 0;
    };
    p.add_example(t, l) as i32
}

/// 1 if two names are the same words in any form.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_same_words(a: *const c_char, b: *const c_char) -> i32 {
    match (unsafe { text(a) }, unsafe { text(b) }) {
        (Some(a), Some(b)) => crate::examples::Same::words_of_any_language(a, b) as i32,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_free(p: *mut Parser) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}
