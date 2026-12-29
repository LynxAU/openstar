//! Which methods of the window classes (`Apollo.*`, from the client's tables, `generated/window_classes.rs`) are built.
//!
//! A method that is not built answers nil without an error, so that the addons written against the whole class run on: a name
//! no module registers through `Wnd`'s index metamethod, one that is known to be missing through [`crate::window`]'s `stub`.
//! Both only log. [`unbuilt`] finds them for the roadmap (`docs/LUA_NATIVES_TODO.md`) and the headless `unbuilt`.

use std::cell::RefCell;
use std::collections::BTreeSet;

use mlua::{Lua, ObjectLike, Value};

use crate::generated::window_classes::WINDOW_CLASSES;

thread_local! {
    /// The (class, name) of every method registered as a no-op. The registrations have no Lua state at hand, and make the
    /// same ones in each.
    static STUBS: RefCell<BTreeSet<(&'static str, &'static str)>> = const { RefCell::new(BTreeSet::new()) };
}

/// Takes `class:name` down as a method that only logs.
pub(crate) fn stubbed(class: &'static str, name: &'static str) {
    STUBS.with_borrow_mut(|s| s.insert((class, name)));
}

/// The classes no window here is one of. Their windows are plain ones: what they share the name of with another class does
/// nothing on them.
const UNMODELLED: [&str; 12] = [
    "ComboBox",
    "DragDropFrame",
    "IconListBox",
    "MannequinSlotWindow",
    "Menu",
    "MenuBarWindow",
    "ModelWindow",
    "MovieWindow",
    "ProtostarMapWindow",
    "SendEmailButton",
    "TickerWnd",
    "TreeControl",
];

/// Names another class's method answers to and that do nothing on a window of this one.
const NOT_THEIRS: [(&str, &str); 2] = [("BuffWindow", "SetUnit"), ("CostumeWindow", "SetOverlay")];

/// Whether some window class has a method `name`.
pub(crate) fn is_window_method(name: &str) -> bool {
    WINDOW_CLASSES.iter().any(|(_, methods)| methods.iter().any(|(n, _)| *n == name))
}

/// A window class's method that is not built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WindowMethod {
    /// `Apollo.GridWindow`; `Apollo.Window` for what every window has.
    pub class: &'static str,
    pub name: &'static str,
    pub addr: u64,
}

/// Every method of the window classes, with the client's address.
pub fn window_classes() -> &'static [(&'static str, &'static [(&'static str, u64)])] {
    WINDOW_CLASSES
}

/// The methods of the window classes that are not built, in the tables' order.
pub fn unbuilt(lua: &Lua) -> mlua::Result<Vec<WindowMethod>> {
    let window = lua.create_proxy::<crate::window::Wnd>()?;
    let own = [
        ("ApolloColor", lua.create_proxy::<crate::color::ApolloColor>()?),
        ("ApolloTimer", lua.create_proxy::<crate::apollo::ApolloTimerHandle>()?),
        ("WindowLocation", lua.create_proxy::<crate::window::WindowLocation>()?),
        ("XmlDoc", lua.create_proxy::<crate::window::XmlDoc>()?),
    ];
    // Asked only now, as making the proxies registers the methods.
    let stubs = STUBS.with_borrow(Clone::clone);
    let mut out = Vec::new();
    for &(class, methods) in WINDOW_CLASSES {
        let short = class.trim_start_matches("Apollo.");
        let proxy = own.iter().find(|(c, _)| *c == short).map_or(&window, |(_, p)| p);
        for &(name, addr) in methods {
            let registered = || matches!(proxy.get::<Value>(name), Ok(Value::Function(_)));
            let missing = UNMODELLED.contains(&short)
                || NOT_THEIRS.contains(&(short, name))
                || stubs.contains(&(short, name))
                || !registered();
            if missing {
                out.push(WindowMethod { class, name, addr });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_method_that_only_logs_is_not_built() {
        let lua = Lua::new();
        let missing = unbuilt(&lua).unwrap();
        let built = |class: &str, name: &str| {
            assert!(WINDOW_CLASSES.iter().any(|(c, m)| *c == class && m.iter().any(|(n, _)| *n == name)), "{class}:{name}");
            !missing.iter().any(|m| m.class == class && m.name == name)
        };
        for (class, name) in [("Window", "SetText"), ("ColorPicker", "SetColor"), ("XmlDoc", "ToString"), ("ApolloTimer", "Start")] {
            assert!(built(&format!("Apollo.{class}"), name), "{class}:{name}");
        }
        // Registered as a no-op.
        for (class, name) in [("Window", "GetFrame"), ("GridWindow", "HitTest"), ("XmlDoc", "AddTable")] {
            assert!(!built(&format!("Apollo.{class}"), name), "{class}:{name}");
        }
        // Registered by no module, and only for other classes.
        assert!(!built("Apollo.CostumeWindow", "SetQuality"));
        assert!(!built("Apollo.CostumeWindow", "SetOverlay"));
        assert!(!built("Apollo.BuffWindow", "SetUnit") && built("Apollo.BuffContainerWindow", "SetUnit"));
        assert!(!built("Apollo.TreeControl", "DeleteAll"));
    }

    #[test]
    fn a_stub_counts_from_when_it_is_registered() {
        STUBS.with_borrow(|s| assert!(!s.contains(&("Window", "SetText"))));
        stubbed("Window", "SetText");
        let missing = unbuilt(&Lua::new()).unwrap();
        assert!(missing.iter().any(|m| (m.class, m.name) == ("Apollo.Window", "SetText")));
        STUBS.with_borrow_mut(|s| s.remove(&("Window", "SetText")));
    }
}
