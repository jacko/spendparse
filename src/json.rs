//! A small JSON writer (no parser needed: the runtime only produces JSON).

use alloc::string::String;
use core::fmt::Write;

pub struct Json {
    pub s: String,
    first: bool,
}

impl Default for Json {
    fn default() -> Self {
        Json { s: String::new(), first: true }
    }
}

impl Json {
    fn sep(&mut self) {
        if !self.first {
            self.s.push(',');
        }
        self.first = false;
    }

    pub fn open_obj(&mut self) {
        self.sep();
        self.s.push('{');
        self.first = true;
    }
    pub fn close_obj(&mut self) {
        self.s.push('}');
        self.first = false;
    }
    pub fn open_arr(&mut self) {
        self.sep();
        self.s.push('[');
        self.first = true;
    }
    pub fn close_arr(&mut self) {
        self.s.push(']');
        self.first = false;
    }

    /// The next value is this key's.
    pub fn key(&mut self, k: &str) {
        self.sep();
        escape(&mut self.s, k);
        self.s.push(':');
        self.first = true;
    }

    pub fn str(&mut self, v: &str) {
        self.sep();
        escape(&mut self.s, v);
    }
    pub fn opt_str(&mut self, v: Option<&str>) {
        match v {
            Some(v) => self.str(v),
            None => self.null(),
        }
    }
    pub fn null(&mut self) {
        self.sep();
        self.s.push_str("null");
    }
    pub fn bool(&mut self, v: bool) {
        self.sep();
        self.s.push_str(if v { "true" } else { "false" });
    }
    pub fn num(&mut self, v: f64) {
        self.sep();
        if v.is_finite() {
            let _ = write!(self.s, "{v}");
        } else {
            self.s.push_str("null");
        }
    }
    pub fn opt_num(&mut self, v: Option<f64>) {
        match v {
            Some(v) => self.num(v),
            None => self.null(),
        }
    }
    pub fn int(&mut self, v: i64) {
        self.sep();
        let _ = write!(self.s, "{v}");
    }
}

fn escape(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
