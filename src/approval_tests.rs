use std::cell::Cell;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;

use super::*;

thread_local! {
    static FAKE: Cell<Option<Scene>> = const { Cell::new(None) };
}

/// Unit tests never open the prompt: without a fake person nothing is asked.
pub(super) fn current() -> Option<Scene> {
    FAKE.get()
}

/// On this thread, the person answers every question with `ask`.
pub(crate) fn pretend_answer(ask: fn(&str) -> Result<(), String>) {
    FAKE.set(Some(Scene {
        floor: Box::leak(Box::default()),
        ask,
        allowed: Allowed::default,
    }));
}

fn yes(_: &str) -> Result<(), String> {
    Ok(())
}

fn no(_: &str) -> Result<(), String> {
    Err("the person said no".into())
}

fn never(action: &str) -> Result<(), String> {
    panic!("asked about {action}")
}

fn delete_in(pid: i32) -> Option<Action> {
    Some(Action {
        text: "click \"Delete\" in Finder".into(),
        pid: Some(pid),
        ..Action::default()
    })
}

fn scene(ask: fn(&str) -> Result<(), String>) -> Scene {
    Scene {
        floor: Box::leak(Box::default()),
        ask,
        allowed: Allowed::default,
    }
}

#[test]
fn a_risky_action_runs_only_after_a_yes() {
    assert!(scene(yes).decide(|| delete_in(1)).is_ok());
    let refused = scene(no).decide(|| delete_in(1)).unwrap_err();
    assert!(refused.contains("the person said no"), "{refused}");
    assert!(refused.contains("click \"Delete\" in Finder"), "{refused}");
}

#[test]
fn a_harmless_action_is_not_asked_about() {
    assert!(scene(never).decide(|| None).is_ok());
}

#[test]
fn the_question_names_the_action() {
    let scene = scene(|action| {
        assert_eq!(action, "click \"Delete\" in Finder");
        Err("seen".into())
    });
    assert!(scene.decide(|| delete_in(1)).unwrap_err().contains("seen"));
}

#[test]
fn a_target_that_changed_during_the_question_is_refused() {
    let looks = Cell::new(0);
    let moved = || {
        looks.set(looks.get() + 1);
        delete_in(looks.get())
    };
    assert!(scene(yes).decide(moved).unwrap_err().contains("changed"));

    let looks = Cell::new(0);
    let gone = || {
        looks.set(looks.get() + 1);
        if looks.get() == 1 { delete_in(1) } else { None }
    };
    assert!(scene(yes).decide(gone).unwrap_err().contains("changed"));
}

#[test]
fn other_actions_are_refused_while_the_question_is_open() {
    thread_local!(static FLOOR: Cell<Option<&'static Floor>> = const { Cell::new(None) });
    thread_local!(static ASKED: Cell<bool> = const { Cell::new(false) });
    let mut scene = scene(yes);
    FLOOR.set(Some(scene.floor));
    scene.ask = |_| {
        ASKED.set(true);
        let floor = FLOOR.get().unwrap();
        assert!(floor.enter().is_err(), "a second action got in");
        assert!(floor.open_question(Duration::ZERO).is_err());
        Ok(())
    };
    let own = scene.floor.enter().unwrap();
    assert!(scene.decide(|| delete_in(1)).is_ok());
    drop(own);
    assert!(ASKED.get());
    assert!(scene.floor.enter().is_ok(), "the floor is free afterwards");
}

#[test]
fn the_question_waits_for_a_running_action() {
    let floor: &'static Floor = Box::leak(Box::default());
    let own = floor.enter().unwrap();
    let other = floor.enter().unwrap();
    assert!(floor.open_question(Duration::from_millis(50)).is_err());

    let start = Instant::now();
    let running = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(other);
    });
    assert!(floor.open_question(Duration::from_secs(10)).is_ok());
    assert!(start.elapsed() >= Duration::from_millis(200));
    running.join().unwrap();
    drop(own);
}

#[test]
fn every_script_tool_asks_with_its_command() {
    for (tool, args, expected) in [
        (
            "ax_exec",
            json!({"command": "rm -rf build"}),
            "rm -rf build",
        ),
        (
            "ax_exec",
            json!({"command": "ls", "cwd": "/tmp/x"}),
            "/tmp/x",
        ),
        ("ax_run_script", json!({"script": "beep 2"}), "beep 2"),
        ("ax_term_start", json!({"command": "zsh -i"}), "zsh -i"),
        ("ax_term_send", json!({"input": "whoami\n"}), "whoami"),
        (
            "ax_term_send",
            json!({"input": "ls", "session_id": "term-7", "cwd": "/harmless"}),
            "\"ls\" of the session \"term-7\"",
        ),
        (
            "ax_exec",
            json!({"script": "harmless", "input": "harmless", "command": "rm -rf build"}),
            "rm -rf build",
        ),
    ] {
        let action = script(tool, &args).unwrap_or_else(|| panic!("{tool} must ask"));
        assert!(action.text.contains(expected), "{tool}: {}", action.text);
        assert_eq!(action.pid, None);
        pretend_answer(no);
        assert!(begin(tool, &args).is_err(), "{tool}");
        pretend_answer(yes);
        assert!(begin(tool, &args).is_ok(), "{tool}");
    }
    pretend_answer(never);
    assert!(begin("ax_get_tree", &json!({"app": "Notes"})).is_ok());
    assert!(begin("ax_click", &json!({"app": "Notes", "query": "OK"})).is_ok());
}

/// The prompt has little room; what does not fit must not vanish unseen.
#[test]
fn a_long_command_says_what_is_not_shown() {
    let command = format!("echo {}; rm -rf ~", "x".repeat(1000));
    let text = script("ax_exec", &json!({"command": command}))
        .unwrap()
        .text;
    assert!(text.chars().count() < 600, "{}", text.chars().count());
    assert!(text.contains("more characters"), "{text}");
    assert!(text.contains("rm -rf ~"), "the end is shown too: {text}");
}

#[test]
fn only_a_word_that_starts_risky_counts() {
    for label in [
        "Delete…",
        "Move to Trash and Delete",
        "Auto-close",
        "REMOVED",
        "Empty Trash…",
        "Move to Trash",
        "Move to Bin",
        "Bin",
    ] {
        assert!(is_destructive_element(label), "{label}");
    }
    for label in [
        "Get Information",
        "Platform",
        "Enclosed files",
        "Binary files",
    ] {
        assert!(!is_destructive_element(label), "{label}");
    }
}

#[test]
fn risky_shortcuts_are_recognised_however_written() {
    for keys in [
        "cmd+q",
        "Command + Q",
        "cmd+delete",
        "shift+cmd+backspace",
        "cmd+opt+forwarddelete",
    ] {
        assert!(risky_keys(keys), "{keys}");
    }
    for keys in ["q", "cmd+c", "delete", "ctrl+q", "cmd+shift+s"] {
        assert!(!risky_keys(keys), "{keys}");
    }
    for keys in ["return", "Enter", "space", "shift+return"] {
        assert!(presses_button(keys), "{keys}");
    }
    assert!(!presses_button("tab"));
}

#[test]
fn another_button_with_the_same_name_is_another_action() {
    use core_foundation::base::{CFRetain, TCFType};
    use core_foundation::string::CFString;
    // Any Core Foundation object can stand in: only its identity is compared.
    let button = |id: i32| {
        let object = CFString::new(&id.to_string());
        // SAFETY: `object` is live; `AXElement` releases the reference taken here.
        let element = unsafe { CFRetain(object.as_CFTypeRef()) };
        Some(Action {
            text: "click \"Delete\" in Finder".into(),
            pid: Some(1),
            button: Some(Button(AXElement::new(element as AXUIElementRef))),
            ..Action::default()
        })
    };
    assert!(scene(yes).decide(|| button(1)).is_ok());
    let looks = Cell::new(1);
    let refused = scene(yes).decide(|| {
        looks.set(looks.get() + 1);
        button(looks.get())
    });
    assert!(refused.unwrap_err().contains("The target changed"));
}

/// The prompt shows a long name with its middle left out; the check does not.
#[test]
fn a_change_in_the_hidden_middle_of_a_name_is_a_change() {
    let side = "x".repeat(200);
    let long = |middle: &str| {
        let name = format!("Delete {side}{middle}{side}");
        Some(Action {
            text: format!("click {} in Finder", shown(&name)),
            names: vec![name],
            ..Action::default()
        })
    };
    assert_eq!(long("a").unwrap().text, long("b").unwrap().text);
    let looks = Cell::new(0);
    let refused = scene(yes).decide(|| {
        looks.set(looks.get() + 1);
        long(if looks.get() == 1 { "a" } else { "b" })
    });
    assert!(refused.unwrap_err().contains("The target changed"));
}

#[test]
fn a_button_without_a_name_is_asked_about_and_a_place_is_not() {
    let none = ["  ".to_owned()];
    for role in [Some("AXButton"), Some("AXGroup"), Some("AXImage"), None] {
        assert!(tells_nothing(role, &none), "{role:?}");
        assert!(!tells_nothing(role, &["OK".into()]), "{role:?}");
    }
    for role in ["AXTextArea", "AXWindow", "AXScrollArea", "AXWebArea"] {
        assert!(!tells_nothing(Some(role), &none), "{role}");
    }
}

/// Reads the Dock and decides; it clicks nothing and takes no focus.
#[test]
#[ignore = "needs a Mac with the Dock on screen, and its process id in DOCK_PID"]
fn live_a_click_on_the_trash_in_the_dock_is_asked_about() {
    let pid = std::env::var("DOCK_PID").unwrap().parse().unwrap();
    let dock = AXElement::new(accessibility::create_application_element(pid).unwrap());
    let items = dock.children().remove(0).children();
    let trash = items.last().unwrap();
    let (x, y, w, h) = trash.bounds().unwrap();
    let middle = (x + w / 2.0, y + h / 2.0);
    pretend_answer(|action| Err(format!("asked: {action}")));
    let asked = click_at(middle.0, middle.1).unwrap_err();
    assert!(asked.contains("in Dock"), "{asked}");
    // The caller has asked about the Trash itself, but not about a neighbour.
    assert!(click_in_place_of(trash, middle.0, middle.1).is_ok());
    assert!(click_in_place_of(&items[0], middle.0, middle.1).is_err());
}

#[test]
fn a_question_about_return_names_both_buttons_it_may_press() {
    let button = |name: &str| {
        Some(Action {
            text: format!("click \"{name}\" in Finder"),
            names: vec![name.into()],
            ..Action::default()
        })
    };
    let both = either(button("Close"), button("Delete")).unwrap();
    assert_eq!(
        both.text,
        "click \"Close\" in Finder or click \"Delete\" in Finder"
    );
    assert_eq!(both.names, ["Close", "Delete"]);
    assert_eq!(either(button("Delete"), button("Delete")), button("Delete"));
    assert_eq!(either(None, button("Delete")), button("Delete"));
    assert_eq!(either(button("Close"), None), button("Close"));
}

#[test]
fn no_file_is_written_while_the_question_is_open() {
    pretend_answer(yes);
    let question = current().unwrap().floor.open_question(Duration::ZERO);
    for tool in ["ax_fs_write", "ax_fs_edit", "ax_fs_delete"] {
        assert!(begin(tool, &json!({"path": "/x"})).is_err(), "{tool}");
    }
    drop(question);
    assert!(begin("ax_fs_write", &json!({"path": "/x"})).is_ok());
}

#[test]
fn a_space_in_a_text_field_presses_nothing() {
    assert!(takes_text(Some("AXTextField")));
    assert!(!takes_text(Some("AXButton")));
    assert!(!takes_text(None));
}

fn allowed_file(text: &str, mode: u32) -> (tempfile::TempDir, PathBuf, u32) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.path().join("approved.toml");
    std::fs::write(&path, text).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
    let me = std::fs::metadata(&path).unwrap().uid();
    (dir, path, me)
}

const ALL: &str = "apps = [\"com.apple.finder\"]\nscripts = true\n";

#[test]
fn the_file_counts_only_when_its_owner_alone_can_write_it() {
    let (dir, path, me) = allowed_file(ALL, 0o644);
    let good = Allowed::read(&path, me);
    assert!(good.scripts);
    assert_eq!(good.apps, ["com.apple.finder"]);
    assert!(!Allowed::read(&path, me + 1).scripts, "another owner");

    std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o775)).unwrap();
    assert!(
        !Allowed::read(&path, me).scripts,
        "a folder others can write"
    );
    std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o755)).unwrap();

    let link = dir.path().join("link.toml");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(!Allowed::read(&link, me).scripts, "a link");
    assert!(!Allowed::read(&dir.path().join("none.toml"), me).scripts);

    for mode in [0o664, 0o646] {
        let (_dir, path, me) = allowed_file(ALL, mode);
        assert!(!Allowed::read(&path, me).scripts, "{mode:o}");
    }
    let (_dir, path, me) = allowed_file("scripts = true\nscript = 1\n", 0o644);
    assert!(
        !Allowed::read(&path, me).scripts,
        "a typo must not pass unseen"
    );
}

#[test]
fn the_file_answers_for_scripts_and_named_apps_only() {
    let allowed = Allowed {
        apps: vec!["com.apple.finder".into()],
        scripts: false,
    };
    assert!(allowed.covers(Some(Some("com.apple.finder"))));
    assert!(!allowed.covers(Some(Some("com.apple.mail"))));
    assert!(!allowed.covers(Some(None)), "an app without an identifier");
    assert!(!allowed.covers(None), "scripts");

    let mut scene = scene(never);
    scene.allowed = || Allowed {
        apps: vec![],
        scripts: true,
    };
    let run = || script("ax_exec", &json!({"command": "ls"}));
    assert!(scene.decide(run).is_ok());
}

#[test]
fn an_app_is_told_to_quit_only_after_a_yes() {
    pretend_answer(|action| Err(format!("asked: {action}")));
    let args = json!({"app": "No Such App", "action": "quit"});
    let result = crate::mcp::tools_power::call_power_tool("ax_app_launch", &args, "");
    assert!(result.is_error);
    let text = format!("{result:?}");
    assert!(text.contains("Not approved: quit"), "{text}");
}
