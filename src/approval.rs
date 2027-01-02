//! A risky action waits for the fingerprint or password of the person at the Mac.
//!
//! The agent cannot give either, and unlike a dialog no program can press it.
//! Only the MCP server asks: on the command line the person types the command.

use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::AXElement;
use crate::accessibility::{self, AXUIElementRef};
use crate::mcp::elicitation::is_destructive_element;
use crate::mcp::protocol::ToolCallResult;

/// How long the prompt stays open, and how long it waits for a running action.
const PATIENCE: Duration = Duration::from_secs(60);

/// What the person is asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Action {
    /// Completes "axterminator is trying to …".
    text: String,
    /// Every name of the button in full; `text` has one, perhaps shortened.
    names: Vec<String>,
    /// The app acted on; `None` if it cannot be known, as for a command. Only an
    /// approval of scripts covers that, since a script can do anything.
    pid: Option<i32>,
    /// The button pressed: another one with the same name is another action.
    button: Option<Button>,
}

#[derive(Debug, Clone)]
struct Button(AXElement);

impl PartialEq for Button {
    fn eq(&self, other: &Self) -> bool {
        accessibility::same_element(self.0.element, other.0.element)
    }
}

impl Eq for Button {}

// ---------------------------------------------------------------------------
// One question at a time, and nothing else moves meanwhile
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Floor {
    state: Mutex<FloorState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct FloorState {
    /// Tool calls that are changing something now.
    acting: usize,
    asking: bool,
}

/// Held by a tool call while it may change something.
#[derive(Debug)]
pub(crate) struct Turn(Option<&'static Floor>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(floor) = self.0 {
            crate::person::approval_ends();
            floor.lock().acting -= 1;
            floor.changed.notify_all();
        }
    }
}

/// Held while the prompt is open.
struct Question(&'static Floor);

impl Drop for Question {
    fn drop(&mut self) {
        self.0.lock().asking = false;
    }
}

const OPEN: &str = "the person at this Mac is being asked about another action. Try again later.";

impl Floor {
    fn lock(&self) -> MutexGuard<'_, FloorState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enter(&'static self) -> Result<Turn, String> {
        let mut state = self.lock();
        if state.asking {
            return Err(OPEN.into());
        }
        state.acting += 1;
        Ok(Turn(Some(self)))
    }

    /// Called by the one action that has to ask, so one turn is its own.
    fn open_question(&'static self, patience: Duration) -> Result<Question, String> {
        let mut state = self.lock();
        if state.asking {
            return Err(OPEN.into());
        }
        state.asking = true;
        // From here on `Question` clears the flag, also on the way out.
        drop(state);
        let question = Question(self);
        let (state, waited) = self
            .changed
            .wait_timeout_while(self.lock(), patience, |s| s.acting > 1)
            .unwrap_or_else(|e| e.into_inner());
        drop(state);
        if waited.timed_out() {
            return Err("another action is still running. Try again later.".into());
        }
        Ok(question)
    }
}

// ---------------------------------------------------------------------------
// Approval given beforehand, for runs nobody watches
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Allowed {
    /// Bundle identifiers of apps in which nothing is asked.
    apps: Vec<String>,
    /// Commands and scripts run without a question.
    scripts: bool,
}

impl Allowed {
    /// The file counts only if nobody but `owner` can write it or its folder.
    /// Anything else, a mistake in it included, approves nothing.
    fn read(path: &Path, owner: u32) -> Self {
        // Do not follow a link, and do not wait for the other end of a pipe.
        const O_NOFOLLOW_NONBLOCK: i32 = 0x0100 | 0x0004;
        let safe = |m: &std::fs::Metadata| m.uid() == owner && m.mode() & 0o022 == 0;
        let text = || {
            let folder = path.parent()?.symlink_metadata().ok()?;
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(O_NOFOLLOW_NONBLOCK)
                .open(path)
                .ok()?;
            let meta = file.metadata().ok()?;
            if !(folder.is_dir() && safe(&folder) && meta.is_file() && safe(&meta)) {
                return None;
            }
            let mut text = String::new();
            file.read_to_string(&mut text).ok()?;
            Some(text)
        };
        text()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// `None` is a command; `Some(None)` an app without an identifier.
    fn covers(&self, app: Option<Option<&str>>) -> bool {
        match app {
            None => self.scripts,
            Some(id) => id.is_some_and(|id| self.apps.iter().any(|a| a == id)),
        }
    }
}

// ---------------------------------------------------------------------------
// The decision
// ---------------------------------------------------------------------------

/// Where the answers come from: the prompt, or a test.
#[derive(Clone, Copy)]
struct Scene {
    floor: &'static Floor,
    ask: fn(&str) -> Result<(), String>,
    allowed: fn() -> Allowed,
}

impl Scene {
    /// Ask about the action `look` finds, if it finds one. It looks again after
    /// the answer: the app may have changed while the prompt was open.
    fn decide(&self, look: impl Fn() -> Option<Action>) -> Result<(), String> {
        let Some(action) = look() else {
            return Ok(());
        };
        let refused = |why: &str| format!("Not approved: {}. {why}", action.text);
        let app = action.pid.map(|pid| app_named(pid).1);
        if (self.allowed)().covers(app.as_ref().map(Option::as_deref)) {
            return Ok(());
        }
        let question = self.floor.open_question(PATIENCE);
        let _question = question.map_err(|e| refused(&e))?;
        (self.ask)(&action.text).map_err(|e| refused(&e))?;
        if look().as_ref() != Some(&action) {
            return Err(refused("The target changed while the question was open."));
        }
        crate::person::just_approved();
        // They may have gone back to work while the question was open.
        crate::person::check(action.pid)
    }
}

fn decide(look: impl Fn() -> Option<Action>) -> Result<(), String> {
    current().map_or(Ok(()), |scene| scene.decide(look))
}

/// Take a turn for a tool call, and ask first if it runs a command. Keep the
/// turn until the call has finished.
pub(crate) fn begin(tool: &str, args: &Value) -> Result<Turn, ToolCallResult> {
    // A file changed during the question could be the script the person approves.
    let writes = matches!(tool, "ax_fs_write" | "ax_fs_edit" | "ax_fs_delete");
    let Some(scene) = current().filter(|_| writes || crate::person::acts(tool, args)) else {
        return Ok(Turn(None));
    };
    let turn = scene.floor.enter().map_err(|e| format!("Refused: {e}"));
    turn.and_then(|turn| scene.decide(|| script(tool, args)).map(|()| turn))
        .map_err(|e| crate::person::mark(ToolCallResult::error(e)))
}

/// Ask before a click on a button such as "Delete", or on one without a name.
pub(crate) fn click(element: &AXElement) -> Result<(), String> {
    decide(|| press(element).or_else(|| nameless(element)))
}

/// Ask before a click at a position. What cannot be read there counts as risky.
pub(crate) fn click_at(x: f64, y: f64) -> Result<(), String> {
    decide(|| match accessibility::element_at(x, y) {
        Ok(found) => {
            let found = AXElement::new(found);
            press(&found).or_else(|| nameless(&found))
        }
        Err(_) => Some(Action {
            text: format!("click at {x}, {y}, where it cannot read what is there"),
            ..Action::default()
        }),
    })
}

/// Ask before a click at the middle of `element`, if something else lies there.
/// About `element` itself the caller has asked already.
pub(crate) fn click_in_place_of(element: &AXElement, x: f64, y: f64) -> Result<(), String> {
    if current().is_none() {
        return Ok(());
    }
    match accessibility::element_at(x, y).map(AXElement::new) {
        Ok(there)
            if same(&pressed(&there), &pressed(element))
                && (press(&there).is_none() || press(element).is_some()) =>
        {
            Ok(())
        }
        _ => click_at(x, y),
    }
}

/// Ask before a drag. One that ends where it began is a click, and one that ends
/// on the Trash or a button such as "Delete" throws away what it carries.
pub(crate) fn drag(from: (f64, f64), to: (f64, f64)) -> Result<(), String> {
    if current().is_none() {
        return Ok(());
    }
    // A harmless thing is carried without a question, so its change is seen here.
    let carried = || {
        let found = AXElement::new(accessibility::element_at(from.0, from.1).ok()?);
        Some(click_on(&found, ""))
    };
    let before = carried();
    click_at(from.0, from.1)?;
    decide(|| {
        let there = AXElement::new(accessibility::element_at(to.0, to.1).ok()?);
        let target = press(&there)?;
        Some(Action {
            text: target.text.replacen("click", "drop something on", 1),
            ..target
        })
    })?;
    if carried() != before {
        return Err("Not approved: what is dragged changed meanwhile.".into());
    }
    Ok(())
}

/// Ask before an app is told to quit.
pub(crate) fn quit(app: &str) -> Result<(), String> {
    decide(|| {
        Some(Action {
            text: format!("quit {}", shown(app)),
            ..Action::default()
        })
    })
}

/// Ask before Cmd+Q and Cmd+Delete, and before a key that presses a risky button.
pub(crate) fn keys(pid: i32, keys: &str) -> Result<(), String> {
    if risky_keys(keys) {
        return decide(|| {
            Some(Action {
                text: format!("press {} in {}", shown(keys), app_named(pid).0),
                pid: Some(pid),
                ..Action::default()
            })
        });
    }
    if presses_button(keys) {
        return button_key(pid, split_keys(keys).0 != "space");
    }
    Ok(())
}

/// Ask before Return or Space if it would press a risky button in the app. Both
/// press the button with the focus, Return also the default one of the window.
pub(crate) fn button_key(pid: i32, is_return: bool) -> Result<(), String> {
    decide(|| {
        let app = AXElement::new(accessibility::create_application_element(pid).ok()?);
        let inner = |of: &AXElement, attribute| {
            let found = accessibility::get_attribute(of.element, attribute).ok()?;
            Some(AXElement::new(found as AXUIElementRef))
        };
        if let Some(chosen) = inner(&app, "AXMenuBar")
            .and_then(menu_choice)
            .and_then(|e| press(&e))
        {
            return Some(chosen);
        }
        let focused = inner(&app, "AXFocusedUIElement")
            .filter(|e| !takes_text(e.role().as_deref()))
            .and_then(|e| press(&e));
        let default = || press(&inner(&inner(&app, "AXFocusedWindow")?, "AXDefaultButton")?);
        either(focused, is_return.then(default).flatten())
    })
}

/// Return presses the focused button in some apps and the default one in others,
/// so the question names both.
fn either(focused: Option<Action>, default: Option<Action>) -> Option<Action> {
    match (focused, default) {
        (Some(a), Some(b)) if a != b => Some(Action {
            text: format!("{} or {}", a.text, b.text),
            names: [a.names, b.names].concat(),
            ..b
        }),
        (a, b) => a.or(b),
    }
}

// ---------------------------------------------------------------------------
// What is risky
// ---------------------------------------------------------------------------

/// The item chosen in the open menu, if a menu of the menu bar is open.
fn menu_choice(menu_bar: AXElement) -> Option<AXElement> {
    let role = |e: &AXElement, wanted| e.role().as_deref() == Some(wanted);
    let mut at = menu_bar;
    let mut chosen = None;
    // Each submenu adds two levels.
    for _ in 0..16 {
        // All of them first: `AXElement` releases the ones not chosen.
        let inside = at.children();
        let next = inside.into_iter().find(|e| {
            role(e, "AXMenu")
                || accessibility::get_bool_attribute_value(e.element, "AXSelected") == Some(true)
        });
        let Some(next) = next else { break };
        if role(&next, "AXMenuItem") {
            chosen = Some(next.clone());
        }
        at = next;
    }
    chosen
}

/// In a text field the keys write; they do not press it.
fn takes_text(role: Option<&str>) -> bool {
    matches!(role, Some("AXTextField" | "AXTextArea" | "AXComboBox"))
}

/// Parts of a window that are not buttons: a click there moves the focus or
/// selects, and many controls share one.
fn is_place(role: &str) -> bool {
    takes_text(Some(role))
        || matches!(
            role,
            "AXApplication"
                | "AXWindow"
                | "AXSheet"
                | "AXDrawer"
                | "AXWebArea"
                | "AXScrollArea"
                | "AXScrollBar"
                | "AXSplitGroup"
                | "AXSplitter"
                | "AXTabGroup"
                | "AXToolbar"
                | "AXMenuBar"
                | "AXList"
                | "AXTable"
                | "AXOutline"
                | "AXBrowser"
                | "AXColumn"
                | "AXRow"
                | "AXCell"
                | "AXSlider"
                | "AXValueIndicator"
        )
}

fn same(a: &AXElement, b: &AXElement) -> bool {
    accessibility::same_element(a.element, b.element)
}

/// What a click on `element` presses: a click on the text or picture in a button
/// presses the button. Without a button around it, it is `element` itself.
fn pressed(element: &AXElement) -> AXElement {
    let mut at = element.clone();
    for _ in 0..4 {
        match at.role().as_deref() {
            Some("AXStaticText" | "AXImage" | "AXGroup") => {}
            Some(role) if !is_place(role) => return at,
            _ => break,
        }
        let Ok(parent) = accessibility::get_attribute(at.element, "AXParent") else {
            break;
        };
        at = AXElement::new(parent as AXUIElementRef);
    }
    element.clone()
}

/// The names of what a click on `element` presses. Of a text, its words are the
/// name.
fn names(element: &AXElement) -> Vec<String> {
    let of = |e: &AXElement| {
        let words = (e.role().as_deref() == Some("AXStaticText")).then(|| e.value());
        [e.title(), e.description(), e.label(), words.flatten()]
    };
    let names = [of(element), of(&pressed(element))];
    names.into_iter().flatten().flatten().collect()
}

/// The risky press a click on `element` would make.
fn press(element: &AXElement) -> Option<Action> {
    let names = names(element);
    let name = names.iter().find(|name| is_destructive_element(name))?;
    Some(click_on(element, &shown(name)))
}

/// A click on something that does not tell what it is.
fn nameless(element: &AXElement) -> Option<Action> {
    tells_nothing(element.role().as_deref(), &names(element))
        .then(|| click_on(element, "something without a name"))
}

fn tells_nothing(role: Option<&str>, names: &[String]) -> bool {
    !role.is_some_and(is_place) && names.iter().all(|name| name.trim().is_empty())
}

fn click_on(element: &AXElement, what: &str) -> Action {
    let target = pressed(element);
    let pid = accessibility::get_element_pid(target.element).ok();
    let app = pid.map_or_else(|| "an unknown app".into(), |pid| app_named(pid).0);
    Action {
        text: format!("click {what} in {app}"),
        names: names(element),
        pid,
        button: Some(Button(target)),
    }
}

fn script(tool: &str, args: &Value) -> Option<Action> {
    // The field named here is the one the tool runs.
    let (verb, field) = match tool {
        "ax_run_script" => ("run the script", "script"),
        "ax_exec" => ("run the command", "command"),
        "ax_term_start" => ("open a terminal with", "command"),
        "ax_term_send" => ("type in a terminal", "input"),
        _ => return None,
    };
    let words = args[field]
        .as_str()
        .map_or_else(|| args.to_string(), str::to_owned);
    // Only what the tool uses: an agent can add any other argument.
    let (of, field) = match tool {
        "ax_term_send" => ("of the session", "session_id"),
        "ax_exec" | "ax_term_start" => ("in the folder", "cwd"),
        _ => ("", ""),
    };
    let place = args[field]
        .as_str()
        .map_or_else(String::new, |place| format!(" {of} {}", shown(place)));
    Some(Action {
        text: format!("{verb} {}{place}", shown(&words)),
        ..Action::default()
    })
}

/// Text from an app or agent, in quotes on one line. The prompt has little room,
/// so the middle of a long text is left out, and the gap says so.
fn shown(text: &str) -> String {
    const SIDE: usize = 150;
    let chars: Vec<char> = text.escape_debug().collect();
    let hidden = chars.len().saturating_sub(2 * SIDE);
    if hidden == 0 {
        return format!("\"{}\"", chars.iter().collect::<String>());
    }
    let start: String = chars[..SIDE].iter().collect();
    let end: String = chars[chars.len() - SIDE..].iter().collect();
    format!("\"{start}\" [{hidden} more characters] \"{end}\"")
}

fn split_keys(keys: &str) -> (String, Vec<String>) {
    let mut parts: Vec<String> = keys.split('+').map(|k| k.trim().to_lowercase()).collect();
    (parts.pop().unwrap_or_default(), parts)
}

fn risky_keys(keys: &str) -> bool {
    let (key, modifiers) = split_keys(keys);
    modifiers.iter().any(|m| m == "cmd" || m == "command")
        && matches!(
            key.as_str(),
            "q" | "delete" | "backspace" | "forwarddelete" | "forward_delete"
        )
}

fn presses_button(keys: &str) -> bool {
    matches!(split_keys(keys).0.as_str(), "return" | "enter" | "space")
}

// ---------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------

/// The app's name and bundle identifier.
fn app_named(pid: i32) -> (String, Option<String>) {
    use objc::runtime::{Class, Object};
    use objc::{msg_send, sel, sel_impl};

    let text = |s: *mut Object| {
        use core_foundation::base::TCFType;
        use core_foundation::string::{CFString, CFStringRef};
        // SAFETY: `s` is nil or an NSString, which is also a CFString.
        (!s.is_null())
            .then(|| unsafe { CFString::wrap_under_get_rule(s as CFStringRef) }.to_string())
    };
    let found = objc::rc::autoreleasepool(|| {
        let class = Class::get("NSRunningApplication")?;
        // SAFETY: documented selectors with matching types; nil is checked.
        unsafe {
            let app: *mut Object = msg_send![class, runningApplicationWithProcessIdentifier: pid];
            if app.is_null() {
                return None;
            }
            let id: *mut Object = msg_send![app, bundleIdentifier];
            let name: *mut Object = msg_send![app, localizedName];
            Some((text(name), text(id)))
        }
    });
    let (name, id) = found.unwrap_or_default();
    (name.unwrap_or_else(|| format!("process {pid}")), id)
}

#[cfg(not(test))]
mod live {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use objc::runtime::{BOOL, Class, Object, YES};
    use objc::{msg_send, sel, sel_impl};

    use super::{Allowed, Floor, FloorState, PATIENCE, Scene};

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    const ALLOWED_FILE: &str = "/Library/Application Support/axterminator/approved.toml";

    static ENFORCED: AtomicBool = AtomicBool::new(false);
    static FLOOR: Floor = Floor {
        state: std::sync::Mutex::new(FloorState {
            acting: 0,
            asking: false,
        }),
        changed: std::sync::Condvar::new(),
    };

    /// Ask from now on. The MCP server calls it.
    pub(crate) fn enforce() {
        ENFORCED.store(true, Ordering::Relaxed);
    }

    pub(super) fn current() -> Option<Scene> {
        ENFORCED.load(Ordering::Relaxed).then_some(Scene {
            floor: &FLOOR,
            ask,
            allowed: || Allowed::read(std::path::Path::new(ALLOWED_FILE), 0),
        })
    }

    /// Touch ID, Apple Watch or the Mac password, asked by macOS itself.
    fn ask(action: &str) -> Result<(), String> {
        /// `LAPolicyDeviceOwnerAuthentication`
        const POLICY: isize = 2;
        const NO_WAY: &str = "This Mac cannot ask for a fingerprint or password now.";

        use core_foundation::base::TCFType;
        let reason = core_foundation::string::CFString::new(action);
        let (tell, answer) = mpsc::channel();
        let reply = block::ConcreteBlock::new(move |ok: BOOL, error: *mut Object| {
            // SAFETY: `error` is nil or an NSError.
            let code: isize = if error.is_null() {
                0
            } else {
                unsafe { msg_send![error, code] }
            };
            let _ = tell.send((ok == YES, code));
        })
        .copy();

        objc::rc::autoreleasepool(|| {
            let class = Class::get("LAContext").ok_or(NO_WAY)?;
            // SAFETY: documented selectors with matching types. A CFString is an
            // NSString. The context copies the block, and lives until `release`.
            unsafe {
                let context: *mut Object = msg_send![class, new];
                let no_error = std::ptr::null_mut::<*mut Object>();
                let can: BOOL = msg_send![context, canEvaluatePolicy: POLICY error: no_error];
                let outcome = if can == YES {
                    let text = reason.as_concrete_TypeRef() as *mut Object;
                    let () = msg_send![context, evaluatePolicy: POLICY
                                                localizedReason: text
                                                reply: &*reply];
                    answer.recv_timeout(PATIENCE).ok()
                } else {
                    Some((false, 0))
                };
                let () = msg_send![context, invalidate];
                let () = msg_send![context, release];
                match outcome {
                    Some((true, _)) => Ok(()),
                    Some((false, -1)) => Err("The fingerprint or password was wrong.".into()),
                    Some((false, -2)) => Err("The person at this Mac said no.".into()),
                    Some(_) => Err(NO_WAY.into()),
                    None => Err("Nobody answered within 60 seconds.".into()),
                }
            }
        })
    }
}
#[cfg(not(test))]
use live::current;
#[cfg(not(test))]
pub(crate) use live::enforce;

#[cfg(test)]
pub(crate) fn enforce() {}
#[cfg(test)]
use tests::current;

#[cfg(test)]
#[path = "approval_tests.rs"]
pub(crate) mod tests;
