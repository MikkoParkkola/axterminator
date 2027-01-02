//! The person at the Mac wins: while they use the mouse or keyboard, a tool
//! that would act where they work is refused.
//!
//! The signal is the hardware input clock. Events axterminator posts from a
//! private source at the session level, or to one process, leave it alone; a
//! hand does not. Keys sent
//! through System Events (`ax_undo`, a script) and events other programs post
//! at the HID level do move it, and then count as a person: the safe error.

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::geometry::{CGPoint, CGRect};
use serde_json::{Value, json};

use crate::accessibility;
use crate::mcp::protocol::ToolCallResult;
use crate::mcp::tools::AppRegistry;

/// How long the mouse and keyboard must rest before acting again.
const QUIET_SECS: u8 = 3;

/// Starts every refusal. A caller further up recognises a pause by the whole
/// sentence, which no element name or search text contains by accident.
const PAUSED: &str = "paused by user: the person at this Mac is using the mouse or keyboard here.";

/// Where a tool acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Reads, or changes nothing on the person's screen.
    Nothing,
    /// Changes the app in its `app` argument.
    App,
    /// Moves the shared pointer, changes which app is in front, overwrites the
    /// clipboard, or runs a command whose target cannot be known.
    Shared,
}

/// A tool that acts on the screen belongs in one of the two lists; the test
/// `every_acting_tool_is_classified` names the others.
fn reach(tool: &str, args: &Value) -> Reach {
    match tool {
        "ax_clipboard" if args["action"] == "read" => Reach::Nothing,
        // Focus mode raises the window, maybe over the one the person looks at.
        "ax_click" if args["mode"] == "focus" => Reach::Shared,
        "ax_click_at" | "ax_drag" | "ax_scroll" | "ax_undo" | "ax_window_focus"
        | "ax_window_tile" | "ax_app_launch" | "ax_switch_space" | "ax_destroy_space"
        | "ax_clipboard" | "ax_run_script" | "ax_exec" | "ax_term_start" | "ax_term_send"
        | "ax_test_run" => Reach::Shared,
        "ax_click" | "ax_type" | "ax_set_value" | "ax_key_press" | "ax_window_move"
        | "ax_window_resize" | "ax_window_minimize" | "ax_move_to_space" => Reach::App,
        _ => Reach::Nothing,
    }
}

/// The state of the hardware mouse and keyboard at one moment.
#[derive(Debug, Clone, Copy)]
struct Input {
    /// Seconds since the last hardware event.
    idle_secs: f64,
    /// A mouse button is down. A drag held still sends no events.
    button_held: bool,
}

impl Input {
    fn read() -> Self {
        const HID_SYSTEM_STATE: i32 = 1;
        /// `CGEventType` values of real input: mouse buttons, moves and drags,
        /// keys and modifiers, scrolling, pen. "Any event" would not do: it
        /// also counts the null event that macOS logs when a program posts.
        const INPUT_TYPES: [u32; 16] = [1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 22, 23, 24, 25, 26, 27];

        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
            fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
        }

        // SAFETY: both calls take plain integers and only read system state.
        unsafe {
            Self {
                idle_secs: INPUT_TYPES
                    .iter()
                    .map(|t| CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, *t))
                    // `total_cmp` puts NaN last, so an unreadable type cannot hide a fresh one.
                    .min_by(f64::total_cmp)
                    .unwrap_or(f64::NAN),
                button_held: (0..32).any(|b| CGEventSourceButtonState(HID_SYSTEM_STATE, b)),
            }
        }
    }

    /// A clock without a sensible value counts as a person.
    fn is_person(self) -> bool {
        let rested = self.idle_secs.is_finite() && self.idle_secs >= f64::from(QUIET_SECS);
        self.button_held || !rested
    }
}

/// Whether a tool call acts on the screen or runs a command.
pub(crate) fn acts(tool: &str, args: &Value) -> bool {
    reach(tool, args) != Reach::Nothing
}

thread_local! {
    /// When the person last approved an action of this thread.
    static APPROVED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The keys of a password, or of the approval itself, must not pause the action
/// they approve.
pub(crate) fn just_approved() {
    APPROVED.set(Some(Instant::now()));
}

/// The next call of this thread meets the person again.
pub(crate) fn approval_ends() {
    APPROVED.set(None);
}

/// Whether the last input came before the approval. The key that ends a password
/// comes up a moment after it.
fn belongs_to_approval(input: Input) -> bool {
    const KEY_UP_SECS: f64 = 0.5;
    !input.button_held
        && input.idle_secs.is_finite()
        && APPROVED
            .get()
            .is_some_and(|at| input.idle_secs + KEY_UP_SECS >= at.elapsed().as_secs_f64())
}

/// The input, and whether the person works in the app with a given process id.
type Scene = (Input, fn(i32) -> bool);

/// Refuse to act while a person uses the place the action lands.
///
/// `target` is the process acted on; `None` stands for the shared pointer or
/// an unknown place. Only the MCP server enforces this: on the command line the
/// person has just pressed Return.
pub(crate) fn check(target: Option<i32>) -> Result<(), String> {
    let Some((input, in_use)) = current() else {
        return Ok(());
    };
    if input.is_person() && !belongs_to_approval(input) && target.is_none_or(in_use) {
        return Err(format!(
            "{PAUSED} Try again when they have stopped, or work in an app they are not using."
        ));
    }
    Ok(())
}

/// The answer for a tool call that must wait, or `None` when it may run.
pub(crate) fn refusal(tool: &str, args: &Value, registry: &AppRegistry) -> Option<ToolCallResult> {
    let target = match reach(tool, args) {
        Reach::Nothing => return None,
        Reach::Shared => None,
        // An app that is not connected cannot be compared, so it counts as in use.
        Reach::App => args["app"]
            .as_str()
            .and_then(|app| registry.with_app(app, |a| a.pid).ok()),
    };
    check(target).err().map(|e| mark(ToolCallResult::error(e)))
}

/// Give an error caused by a pause the fields a client can act on. A pause can
/// also start halfway through a call, for example while typing.
pub(crate) fn mark(result: ToolCallResult) -> ToolCallResult {
    if !result.is_error || !result.text().contains(PAUSED) || result.text().starts_with('{') {
        return result;
    }
    ToolCallResult::error(
        json!({
            "paused": true,
            "retry_after_secs": QUIET_SECS,
            "error": result.text(),
        })
        .to_string(),
    )
}

#[cfg(not(test))]
mod live {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ENFORCED: AtomicBool = AtomicBool::new(false);

    /// Switch the pause on for this process. The MCP server calls it.
    pub(crate) fn enforce() {
        ENFORCED.store(true, Ordering::Relaxed);
    }

    pub(super) fn current() -> Option<super::Scene> {
        ENFORCED
            .load(Ordering::Relaxed)
            .then(|| (super::Input::read(), super::in_use as fn(i32) -> bool))
    }
}
#[cfg(not(test))]
use live::current;
#[cfg(not(test))]
pub(crate) use live::enforce;

/// Whether the person works in this app: it has the keyboard, or the window in
/// front or under the pointer is one of its own. Unreadable counts as yes.
#[cfg_attr(test, allow(dead_code))]
fn in_use(pid: i32) -> bool {
    let Some(windows) = windows_front_to_back() else {
        return true;
    };
    let Some(pointer) = pointer() else {
        return true;
    };
    let front = windows.iter().find(|w| w.layer == 0);
    let under = windows.iter().find(|w| w.frame.contains(&pointer));
    front.is_some_and(|w| w.pid == pid)
        || under.is_some_and(|w| w.pid == pid)
        || keyboard_app() == Some(pid)
}

/// The process that receives the keyboard. `NSWorkspace` would answer with an
/// old value here, because this process runs no main run loop.
fn keyboard_app() -> Option<i32> {
    // Kept for the life of the process: releasing it from several threads
    // corrupts its count. An address, because the pointer is not `Sync`.
    static SYSTEM: OnceLock<usize> = OnceLock::new();
    let system = match SYSTEM.get() {
        Some(kept) => *kept,
        None => {
            let created = accessibility::create_system_wide_element().ok()?;
            *SYSTEM.get_or_init(|| created as usize)
        }
    } as accessibility::AXUIElementRef;
    let app = accessibility::get_attribute(system, "AXFocusedApplication").ok()?;
    let pid = accessibility::get_element_pid(app as accessibility::AXUIElementRef).ok();
    accessibility::release_cf(app);
    pid
}

fn pointer() -> Option<CGPoint> {
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    Some(CGEvent::new(source).ok()?.location())
}

struct Window {
    pid: i32,
    /// 0 for a normal window, more for one that floats above them.
    layer: i32,
    frame: CGRect,
}

/// The normal and floating windows on screen. The Dock (layer 20) and the menu
/// bar are left out: the Dock's window is invisible and covers the whole screen.
fn windows_front_to_back() -> Option<Vec<Window>> {
    use core_graphics::window as w;

    let list = w::copy_window_info(
        w::kCGWindowListOptionOnScreenOnly | w::kCGWindowListExcludeDesktopElements,
        w::kCGNullWindowID,
    )?;
    let mut windows = Vec::new();
    for entry in list.iter() {
        // SAFETY: the list holds CFDictionary entries with CFString keys, and
        // `list` outlives this borrow.
        let window: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_get_rule(*entry as CFDictionaryRef) };
        let get = |key: CFStringRef| {
            // SAFETY: `key` is one of the constant window keys below.
            let key = unsafe { CFString::wrap_under_get_rule(key) };
            window.find(&key).map(|v| (*v).clone())
        };
        let number = |key| get(key)?.downcast::<CFNumber>()?.to_i32();
        // SAFETY: constant strings exported by CoreGraphics.
        let (layer, owner, bounds) =
            unsafe { (w::kCGWindowLayer, w::kCGWindowOwnerPID, w::kCGWindowBounds) };
        let frame = get(bounds)
            .and_then(|b| b.downcast::<CFDictionary>())
            .and_then(|b| CGRect::from_dict_representation(&b));
        if let (Some(pid), Some(layer @ 0..20), Some(frame)) = (number(owner), number(layer), frame)
        {
            windows.push(Window { pid, layer, frame });
        }
    }
    Some(windows)
}

#[cfg(test)]
pub(crate) use tests::{enforce, pretend_person_in};

#[cfg(test)]
use tests::current;

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static FAKE: Cell<Option<Scene>> = const { Cell::new(None) };
    }

    /// Unit tests never depend on who touches the mouse meanwhile.
    pub(crate) fn enforce() {}

    pub(super) fn current() -> Option<Scene> {
        FAKE.get()
    }

    /// On this thread, a person has just typed in the apps `in_use` names.
    pub(crate) fn pretend_person_in(in_use: fn(i32) -> bool) {
        pretend(0.2, false, in_use);
    }

    fn pretend(idle_secs: f64, button_held: bool, in_use: fn(i32) -> bool) {
        let input = Input {
            idle_secs,
            button_held,
        };
        FAKE.set(Some((input, in_use)));
    }

    fn refused(tool: &str, args: &Value) -> bool {
        refusal(tool, args, &AppRegistry::default()).is_some()
    }

    /// An event from the hardware source moves the hardware clock, and the
    /// agent's own scroll would then pause it (seen in 9 of 12 scrolls).
    #[test]
    fn every_posted_event_uses_a_private_source() {
        for text in [
            include_str!("element.rs"),
            include_str!("mcp/tools_gui_events.rs"),
            include_str!("mcp/tools_handlers.rs"),
        ] {
            let mut calls = text.split("CGEventSource::new(").skip(1).peekable();
            assert!(calls.peek().is_some(), "the scan must find a call");
            for call in calls {
                assert!(call.starts_with("CGEventSourceStateID::Private)"));
            }
        }
    }

    #[test]
    fn app_in_use_is_refused_and_background_app_goes_on() {
        pretend(0.2, false, |pid| pid == 7);
        assert!(check(Some(7)).is_err());
        assert!(check(Some(8)).is_ok());
    }

    #[test]
    fn a_click_that_raises_a_window_waits_wherever_the_person_is() {
        pretend(0.2, false, |_| false);
        let raise = json!({"app": "Notes", "mode": "focus"});
        assert_eq!(reach("ax_click", &raise), Reach::Shared);
        assert_eq!(reach("ax_click", &json!({"app": "Notes"})), Reach::App);
    }

    #[test]
    fn shared_pointer_and_scripts_wait_wherever_the_person_is() {
        pretend(0.2, false, |_| false);
        for tool in [
            "ax_click_at",
            "ax_drag",
            "ax_scroll",
            "ax_run_script",
            "ax_exec",
        ] {
            assert!(refused(tool, &json!({"app": "Notes"})), "{tool}");
        }
    }

    #[test]
    fn reading_goes_on() {
        pretend(0.0, true, |_| true);
        for tool in ["ax_get_tree", "ax_screenshot", "ax_find", "ax_connect"] {
            assert!(!refused(tool, &json!({"app": "Notes"})), "{tool}");
        }
        assert!(!refused("ax_clipboard", &json!({"action": "read"})));
        assert!(refused("ax_clipboard", &json!({"action": "write"})));
    }

    #[test]
    fn work_resumes_after_three_quiet_seconds() {
        pretend(2.9, false, |_| true);
        assert!(check(None).is_err());
        pretend(3.0, false, |_| true);
        assert!(check(None).is_ok());
    }

    #[test]
    fn the_password_of_an_approval_does_not_pause_the_approved_action() {
        pretend(0.2, false, |_| true);
        assert!(check(None).is_err());
        just_approved();
        assert!(check(None).is_ok());
        pretend(0.2, true, |_| true);
        assert!(check(None).is_err(), "a held mouse button is a person");

        pretend(0.2, false, |_| true);
        APPROVED.set(Instant::now().checked_sub(std::time::Duration::from_secs(5)));
        assert!(check(None).is_err(), "input after the approval is a person");
    }

    #[test]
    fn a_person_who_goes_on_working_after_the_yes_stops_the_action() {
        pretend(0.2, true, |_| true);
        crate::approval::tests::pretend_answer(|_| Ok(()));
        let refused = crate::approval::begin("ax_exec", &json!({"command": "ls"})).unwrap_err();
        assert!(refused.text().contains("\"paused\":true"));
    }

    #[test]
    fn an_approval_ends_with_its_call() {
        pretend(0.2, false, |_| true);
        crate::approval::tests::pretend_answer(|_| Ok(()));
        let turn = crate::approval::begin("ax_exec", &json!({"command": "ls"})).unwrap();
        assert!(check(None).is_ok(), "the approved call goes on");
        drop(turn);
        assert!(check(None).is_err(), "the next call meets a person");
    }

    #[test]
    fn a_held_button_counts_however_long_it_rests() {
        pretend(60.0, true, |_| true);
        assert!(check(None).is_err());
    }

    #[test]
    fn an_unreadable_clock_counts_as_a_person() {
        for idle in [f64::NAN, f64::INFINITY] {
            pretend(idle, false, |_| true);
            just_approved();
            assert!(check(None).is_err(), "{idle} after an approval");
            approval_ends();
        }
        for idle in [f64::NAN, -1.0, f64::INFINITY] {
            pretend(idle, false, |_| true);
            assert!(check(None).is_err(), "{idle}");
        }
    }

    #[test]
    fn an_app_that_cannot_be_compared_counts_as_in_use() {
        pretend(0.2, false, |_| false);
        assert!(refused("ax_window_move", &json!({"app": "Notes"})));
    }

    #[test]
    fn the_answer_says_paused_and_when_to_retry() {
        pretend(0.2, false, |_| true);
        let args = json!({"x": 1, "y": 1});
        let answer = refusal("ax_click_at", &args, &AppRegistry::default()).unwrap();
        let body: Value = serde_json::from_str(answer.text()).unwrap();
        assert!(answer.is_error);
        assert_eq!(body["paused"], true);
        assert_eq!(body["retry_after_secs"], 3);
        assert!(body["error"].as_str().unwrap().starts_with(PAUSED));

        let halfway = mark(ToolCallResult::error(format!("Type failed: {PAUSED}")));
        assert!(halfway.text().contains("\"paused\":true"));
        let other = mark(ToolCallResult::error("Element not found"));
        assert_eq!(other.text(), "Element not found");
        let echoed = mark(ToolCallResult::error("Element not found: 'paused by user'"));
        assert!(!echoed.text().contains("\"paused\":true"));
    }

    /// A new acting tool must be put in `reach` or, with a reason, here.
    #[test]
    fn every_acting_tool_is_classified() {
        const HARMLESS: &[&str] = &[
            // Files, network, sound and notifications: not the screen.
            "ax_fs_write",
            "ax_fs_edit",
            "ax_fs_delete",
            "ax_notify",
            "ax_speak",
            "ax_listen",
            // Own bookkeeping, listening and recording.
            "ax_connect",
            "ax_wait_idle",
            "ax_track_workflow",
            "ax_record",
            "ax_term_close",
            "ax_workflow_create",
            "ax_workflow_step",
            "ax_start_capture",
            "ax_stop_capture",
            "ax_watch_start",
            "ax_watch_stop",
            "ax_camera_capture",
            "ax_gesture_detect",
            "ax_gesture_listen",
            "ax_visual_diff",
            // A browser in a container, and an empty desktop nobody is moved to.
            "ax_browser_launch",
            "ax_browser_stop",
            "ax_create_space",
        ];
        for tool in crate::mcp::tools::all_tools() {
            let acts = reach(tool.name, &json!({})) != Reach::Nothing;
            assert!(
                acts || tool.annotations.read_only || HARMLESS.contains(&tool.name),
                "{} changes something: classify it in person::reach",
                tool.name
            );
        }
    }

    #[test]
    #[ignore = "needs a Mac nobody touches"]
    fn live_own_scroll_leaves_the_hardware_clock_alone() {
        let before = Input::read().idle_secs;
        assert!(before > 1.0, "somebody is using this Mac");
        crate::mcp::tools_gui_events::post_scroll_event(0, 0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let after = Input::read().idle_secs;
        assert!(
            after >= before + 0.15,
            "clock went from {before} to {after}"
        );
    }

    #[test]
    #[ignore = "needs a Mac with a window open"]
    fn live_front_window_is_found() {
        assert!(!windows_front_to_back().unwrap().is_empty());
        assert!(pointer().is_some());
    }
}
