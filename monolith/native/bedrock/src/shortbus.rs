//! The session bus's side of apps' global shortcuts (shortcuts.rs): the desktop portal's backend
//! org.freedesktop.impl.portal.GlobalShortcuts, as org.freedesktop.impl.portal.desktop.bedrock (#66).
//!
//! Two threads: one reads what the portal asks and hands it to the main loop, the other sends what
//! the main loop says, so the compositor never waits on the bus. Only the portal itself (whoever
//! owns org.freedesktop.portal.Desktop, which tells the backend who the app is) is listened to,
//! and what a key did goes to it alone, not to everyone on the bus.

use std::{collections::HashMap, sync::mpsc, time::Duration};

use smithay::reexports::calloop::channel;
use zbus::{
    blocking::{fdo::DBusProxy, Connection, MessageIterator},
    fdo::{RequestNameFlags, RequestNameReply},
    message::{Message, Type},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.bedrock";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const SESSION: &str = "org.freedesktop.impl.portal.Session";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const PROPS: &str = "org.freedesktop.DBus.Properties";
/// the version of the interface spoken (2: ConfigureShortcuts)
const VERSION: u32 = 2;

/// what an app wants a key for, as it said it
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub id: String,
    pub about: String,
    /// the key it would like ("CTRL+SHIFT+m"), if it said one
    pub keys: String,
}

/// one shortcut told back to the app
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub id: String,
    pub about: String,
    /// its key in words ("Ctrl+Shift+M"; empty: none)
    pub keys: String,
}

/// what the portal asks (`from`: its own name on the bus)
#[derive(Debug)]
pub enum In {
    Create { from: String, session: String, app: String, call: Call },
    Bind { request: String, session: String, wishes: Vec<Wish>, call: Call },
    List { session: String, call: Call },
    Configure { session: String },
    CloseSession(String),
    CloseRequest(String),
    /// the portal that had this name is gone, its sessions with it
    Gone(String),
}

/// a question still to be answered
#[derive(Debug, Clone)]
pub struct Call(Message);

#[derive(Debug)]
pub enum Out {
    /// 0 done, 1 the user said no, 2 it couldn't be asked
    Answer { call: Call, code: u32, list: Option<Vec<Told>> },
    Key { to: String, session: String, id: String, time: u64, down: bool },
    Changed { to: String, session: String, list: Vec<Told> },
}

/// the threads started; what Bedrock says goes in the sender (None: no session bus here)
pub fn start(tx: channel::Sender<In>, own_session: bool) -> Option<mpsc::Sender<Out>> {
    // (in a window, for a try: only on a bus it was given)
    if !own_session && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let (out, outs) = mpsc::channel::<Out>();
    let run = move || {
        let conn = match connect() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("global shortcuts: not on the session bus: {e}");
                return;
            }
        };
        tracing::info!("global shortcuts: {NAME} is on the session bus");
        let c = conn.0.clone();
        let _ = std::thread::Builder::new().name("shortcuts-out".into()).spawn(move || {
            for o in outs {
                if let Err(e) = send(&c, o) {
                    tracing::warn!("global shortcuts: {e}");
                }
            }
        });
        read(conn.0, conn.1, tx);
    };
    std::thread::Builder::new().name("shortcuts-in".into()).spawn(run).ok()?;
    Some(out)
}

fn connect() -> zbus::Result<(Connection, MessageIterator)> {
    let c = zbus::blocking::connection::Builder::session()?.method_timeout(Duration::from_secs(5)).max_queued(512).build()?;
    // (listening before the name is there: nothing asked in between is lost)
    let it = MessageIterator::from(&c);
    let bus = DBusProxy::new(&c)?;
    let rule = zbus::MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.DBus")?.member("NameOwnerChanged")?.arg(0, PORTAL)?.build();
    bus.add_match_rule(rule)?;
    match c.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into())? {
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => Ok((c, it)),
        _ => Err(zbus::Error::NameTaken),
    }
}

fn read(conn: Connection, it: MessageIterator, tx: channel::Sender<In>) {
    let Ok(bus) = DBusProxy::new(&conn) else { return };
    for m in it {
        // (the bus is gone: so is the session)
        let Ok(m) = m else { return };
        match m.message_type() {
            Type::Signal => {
                let h = m.header();
                if h.member().is_some_and(|x| x.as_str() == "NameOwnerChanged") && h.sender().is_some_and(|s| s.as_str() == "org.freedesktop.DBus") {
                    if let Ok((name, old, _)) = m.body().deserialize::<(String, String, String)>() {
                        if name == PORTAL && !old.is_empty() && tx.send(In::Gone(old)).is_err() {
                            return;
                        }
                    }
                }
            }
            Type::MethodCall => {
                let from = m.header().sender().map(|s| s.to_string()).unwrap_or_default();
                let portal = zbus::names::BusName::try_from(PORTAL).ok().and_then(|n| bus.get_name_owner(n).ok()).is_some_and(|o| o.as_str() == from);
                // (the version is for anyone: the portal reads it before it has its own name)
                let asks = m.header().interface().is_none_or(|i| [SHORTCUTS, SESSION, REQUEST].contains(&i.as_str()));
                if !portal && asks {
                    let _ = conn.reply_error(&m.header(), "org.freedesktop.DBus.Error.AccessDenied", &"only the desktop portal may ask this");
                    continue;
                }
                match asked(&conn, &m, from) {
                    Ok(Some(i)) => {
                        if tx.send(i).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let _ = conn.reply_error(&m.header(), "org.freedesktop.DBus.Error.InvalidArgs", &e.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}

/// a word of an option list ("" when it isn't there, or isn't a word)
fn word(d: &HashMap<String, OwnedValue>, k: &str) -> String {
    d.get(k).and_then(|v| <&str>::try_from(v).ok()).unwrap_or("").to_string()
}

fn wishes(l: Vec<(String, HashMap<String, OwnedValue>)>) -> Vec<Wish> {
    l.into_iter().map(|(id, d)| Wish { id, about: word(&d, "description"), keys: word(&d, "preferred_trigger") }).collect()
}

fn asked(conn: &Connection, m: &Message, from: String) -> zbus::Result<Option<In>> {
    let h = m.header();
    let body = m.body();
    let (face, what) = (h.interface().map(|i| i.to_string()).unwrap_or_default(), h.member().map(|x| x.to_string()).unwrap_or_default());
    let path = h.path().map(|p| p.to_string()).unwrap_or_default();
    let call = || Call(m.clone());
    let version = |face: &str| if face == SHORTCUTS { VERSION } else { 1 };
    match (face.as_str(), what.as_str()) {
        (SHORTCUTS, "CreateSession") => {
            let (_, session, app, _): (OwnedObjectPath, OwnedObjectPath, String, HashMap<String, OwnedValue>) = body.deserialize()?;
            Ok(Some(In::Create { from, session: session.to_string(), app, call: call() }))
        }
        (SHORTCUTS, "BindShortcuts") => {
            #[allow(clippy::type_complexity)]
            let (request, session, l, _, _): (OwnedObjectPath, OwnedObjectPath, Vec<(String, HashMap<String, OwnedValue>)>, String, HashMap<String, OwnedValue>) = body.deserialize()?;
            Ok(Some(In::Bind { request: request.to_string(), session: session.to_string(), wishes: wishes(l), call: call() }))
        }
        (SHORTCUTS, "ListShortcuts") => {
            let (_, session): (OwnedObjectPath, OwnedObjectPath) = body.deserialize()?;
            Ok(Some(In::List { session: session.to_string(), call: call() }))
        }
        (SHORTCUTS, "ConfigureShortcuts") => {
            let (session, _, _): (OwnedObjectPath, String, HashMap<String, OwnedValue>) = body.deserialize()?;
            conn.reply(&h, &())?;
            Ok(Some(In::Configure { session: session.to_string() }))
        }
        (SESSION, "Close") => {
            conn.reply(&h, &())?;
            Ok(Some(In::CloseSession(path)))
        }
        (REQUEST, "Close") => {
            conn.reply(&h, &())?;
            Ok(Some(In::CloseRequest(path)))
        }
        (PROPS, "GetAll") => {
            let face: String = body.deserialize()?;
            conn.reply(&h, &HashMap::from([("version", Value::from(version(&face)))]))?;
            Ok(None)
        }
        (PROPS, "Get") => {
            let (face, name): (String, String) = body.deserialize()?;
            match name.as_str() {
                "version" => conn.reply(&h, &Value::from(version(&face)))?,
                _ => conn.reply_error(&h, "org.freedesktop.DBus.Error.UnknownProperty", &"no such property")?,
            };
            Ok(None)
        }
        ("org.freedesktop.DBus.Peer", "Ping") => {
            conn.reply(&h, &())?;
            Ok(None)
        }
        _ => {
            conn.reply_error(&h, "org.freedesktop.DBus.Error.UnknownMethod", &"not known here")?;
            Ok(None)
        }
    }
}

fn told(l: Vec<Told>) -> Vec<(String, HashMap<&'static str, Value<'static>>)> {
    l.into_iter().map(|t| (t.id, HashMap::from([("description", Value::from(t.about)), ("trigger_description", Value::from(t.keys))]))).collect()
}

fn send(c: &Connection, o: Out) -> zbus::Result<()> {
    match o {
        Out::Answer { call, code, list } => {
            let mut d: HashMap<&str, Value<'_>> = HashMap::new();
            if let Some(l) = list {
                d.insert("shortcuts", Value::from(told(l)));
            }
            c.reply(&call.0.header(), &(code, d))
        }
        Out::Key { to, session, id, time, down } => {
            let what = if down { "Activated" } else { "Deactivated" };
            let none: HashMap<&str, Value<'_>> = HashMap::new();
            c.emit_signal(Some(to.as_str()), PATH, SHORTCUTS, what, &(ObjectPath::try_from(session)?, id, time, none))
        }
        Out::Changed { to, session, list } => c.emit_signal(Some(to.as_str()), PATH, SHORTCUTS, "ShortcutsChanged", &(ObjectPath::try_from(session)?, told(list))),
    }
}
