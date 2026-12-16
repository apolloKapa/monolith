//! The shell's settings (next.json), as its painters read them (settings::current()); as Strata's
use std::cell::RefCell;
use std::rc::Rc;

thread_local! { static NOW: RefCell<Rc<serde_json::Value>> = RefCell::new(Rc::new(serde_json::Value::Null)); }

pub fn set(v: serde_json::Value) { NOW.with(|n| *n.borrow_mut() = Rc::new(v)); }
pub fn current() -> Rc<serde_json::Value> { NOW.with(|n| n.borrow().clone()) }
