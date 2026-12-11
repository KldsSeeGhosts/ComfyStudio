//! The menu bar on a Mac: Settings in the app menu under ⌘, and the app's commands in File,
//! View and Help, each with the shortcut the window already answers, so the menu bar both
//! teaches the keys and runs the command. Every item lets the window see its keys first,
//! so a focused field keeps ⌘S or ⌘↵ when it wants them. Other platforms have no menu bar
//! to fill and ignore these.

use crate::state::{Page, StudioApp, WorkspaceMode};
use crate::viewer;
use rune::{MenuItem, Tx, scene_clock};

/// One menu bar command: its id, the menu it sits in (`None` is the app menu), its title,
/// its shortcut and what it does.
pub struct Entry {
    pub id: &'static str,
    pub menu: Option<&'static str>,
    pub title: &'static str,
    pub keys: Option<&'static str>,
    pub run: fn(&mut StudioApp, &mut Tx),
    /// Draw a separator line before this item.
    pub group_start: bool,
}

const fn entry(
    id: &'static str,
    menu: Option<&'static str>,
    title: &'static str,
    keys: Option<&'static str>,
    run: fn(&mut StudioApp, &mut Tx),
) -> Entry {
    Entry { id, menu, title, keys, run, group_start: false }
}

const fn after_line(mut e: Entry) -> Entry {
    e.group_start = true;
    e
}

fn show_page(s: &mut StudioApp, page: Page) {
    s.page = page;
}

pub const ENTRIES: &[Entry] = &[
    entry("settings", None, "Settings…", Some("mod+comma"), |s, _| s.settings_open = true),
    entry("new-workflow", Some("File"), "New workflow", Some("mod+t"), |s, _| s.new_workflow_tab()),
    entry("save-workflow", Some("File"), "Save workflow…", Some("mod+s"), |s, _| s.save_dialog_open = true),
    after_line(entry("generate", Some("File"), "Generate", Some("mod+enter"), |s, _| {
        s.generate(scene_clock().now)
    })),
    entry("generate-forever", Some("File"), "Generate forever", Some("mod+shift+enter"), |s, _| {
        s.set_generate_forever(!s.auto_queue, scene_clock().now)
    }),
    entry("show-create", Some("View"), "Create", Some("mod+1"), |s, _| show_page(s, Page::Studio)),
    entry("show-gallery", Some("View"), "Gallery", Some("mod+2"), |s, _| show_page(s, Page::Gallery)),
    entry("show-workflows", Some("View"), "Workflows", Some("mod+3"), |s, _| show_page(s, Page::Workflows)),
    entry("show-models", Some("View"), "Models", Some("mod+4"), |s, _| show_page(s, Page::Manager)),
    entry("show-server", Some("View"), "Server", Some("mod+5"), |s, _| show_page(s, Page::Server)),
    after_line(entry("toggle-graph", Some("View"), "Show or hide graph", Some("mod+g"), |s, _| {
        s.page = Page::Studio;
        match s.workspace_mode {
            WorkspaceMode::App => s.enter_graph_mode(),
            WorkspaceMode::Graph => s.leave_graph_mode(),
        }
    })),
    entry("single-view", Some("View"), "One picture or side by side", Some("mod+shift+g"), |s, _| {
        s.page = Page::Studio;
        s.single_view = !s.single_view;
    }),
    entry("full-screen-viewer", Some("View"), "Open viewer", Some("mod+shift+f"), |s, tx| {
        viewer::open_fullscreen_viewer(s, tx)
    }),
    entry("enter-full-screen", Some("View"), "Enter full screen", Some("ctrl+mod+f"), |_, tx| {
        tx.toggle_full_screen()
    }),
    after_line(entry("toggle-sidebar", Some("View"), "Show or hide sidebar", Some("ctrl+mod+s"), |s, _| {
        s.mac_sidebar_hidden = !s.mac_sidebar_hidden
    })),
    entry("workflow-switcher", Some("View"), "Workflow switcher", Some("mod+shift+b"), |s, _| s.sidebar.toggle()),
    entry("command-palette", Some("View"), "Search and commands", Some("mod+k"), |s, _| s.palette_open = true),
    entry("keyboard-shortcuts", Some("Help"), "Keyboard shortcuts", None, |s, _| s.shortcut_sheet_open = true),
];

/// The native items for [`ENTRIES`].
pub fn items() -> Vec<MenuItem<StudioApp>> {
    let mut out = Vec::new();
    for e in ENTRIES {
        if e.group_start {
            let mut line = MenuItem::separator();
            if let Some(menu) = e.menu {
                line = line.menu(menu);
            }
            out.push(line);
        }
        let mut item = MenuItem::new(e.title, e.run).id(e.id).keys_first();
        if let Some(menu) = e.menu {
            item = item.menu(menu);
        }
        if let Some(keys) = e.keys {
            item = item.key_equivalent(keys.parse().expect("menu shortcut parses"));
        }
        out.push(item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_are_unique_parse_and_read_as_sentences() {
        let mut ids = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for e in ENTRIES {
            assert!(ids.insert(e.id), "duplicate menu id {}", e.id);
            if let Some(k) = e.keys {
                assert!(k.parse::<rune::Shortcut>().is_ok(), "{k} does not parse");
                assert!(keys.insert(k), "two items share {k}");
            }
            // Sentence case: only the first word starts with a capital.
            let later_caps = e.title.split(' ').skip(1).any(|w| w.chars().next().is_some_and(char::is_uppercase));
            assert!(!later_caps, "{} is not sentence case", e.title);
            assert!(!e.title.contains('—'), "{} has an em dash", e.title);
        }
        assert_eq!(items().len(), ENTRIES.len() + ENTRIES.iter().filter(|e| e.group_start).count());
    }
}
