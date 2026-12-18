//! The single shortcut table for the app. Chords are written once here and rendered for the
//! user's platform by [`format_chord`], so Windows never shows macOS glyphs.

/// One row in the shortcut sheet and the source of truth for key handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutDef {
    /// Stable id, used for tests and dispatch.
    pub id: &'static str,
    /// What the user sees in the shortcut sheet.
    pub label: &'static str,
    /// Portable chord, e.g. `mod+enter`, `mod+shift+f`, `left`, `?`.
    /// `mod` means Command on macOS and Ctrl elsewhere.
    pub chord: &'static str,
    /// Grouping for the shortcut sheet.
    pub group: &'static str,
}

pub const WINDOW_FULL_SCREEN: &str = if cfg!(target_os = "macos") {
    "ctrl+mod+f"
} else {
    "f11"
};

pub fn full_screen_label(action: &str) -> String {
    format!("{action} full screen ({})", format_chord(WINDOW_FULL_SCREEN))
}

/// Every shortcut the app registers, in sheet order.
pub fn all_shortcuts() -> &'static [ShortcutDef] {
    const LIST: &[ShortcutDef] = &[
        ShortcutDef {
            id: "take-vary",
            label: "Vary the selected take",
            chord: "v",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-edit",
            label: "Edit the selected take",
            chord: "e",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-animate",
            label: "Animate the selected take",
            chord: "a",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-upscale",
            label: "Upscale the selected take",
            chord: "u",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-rerun",
            label: "Rerun the selected take",
            chord: "r",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-favorite",
            label: "Favorite the selected take",
            chord: "s",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-compare",
            label: "Add or remove from compare",
            chord: "c",
            group: "Takes",
        },
        ShortcutDef {
            id: "compare-open",
            label: "Compare takes",
            chord: "shift+c",
            group: "Takes",
        },
        ShortcutDef {
            id: "take-copy-prompt",
            label: "Copy the selected take's prompt",
            chord: "mod+shift+c",
            group: "Takes",
        },
        ShortcutDef {
            id: "workflow-next",
            label: "Next workflow, keeping the prompt",
            chord: "mod+]",
            group: "Prompt",
        },
        ShortcutDef {
            id: "workflow-previous",
            label: "Previous workflow, keeping the prompt",
            chord: "mod+[",
            group: "Prompt",
        },
        ShortcutDef {
            id: "take-graph",
            label: "Open take in graph",
            chord: "g",
            group: "Takes",
        },
        ShortcutDef {
            id: "source-detach",
            label: "Back to Create",
            chord: "esc",
            group: "Takes",
        },
        ShortcutDef {
            id: "generate",
            label: "Generate",
            chord: "mod+enter",
            group: "Studio",
        },
        ShortcutDef {
            id: "generate-forever",
            label: "Generate forever, on or off",
            chord: "mod+shift+enter",
            group: "Studio",
        },
        ShortcutDef {
            id: "single-view",
            label: "One picture or the whole feed",
            chord: "mod+shift+g",
            group: "Studio",
        },
        ShortcutDef {
            id: "command-palette",
            label: "Command palette",
            chord: "mod+k",
            group: "General",
        },
        ShortcutDef {
            id: "page-studio",
            label: "Studio",
            chord: "mod+1",
            group: "Pages",
        },
        ShortcutDef {
            id: "page-gallery",
            label: "Gallery",
            chord: "mod+2",
            group: "Pages",
        },
        ShortcutDef {
            id: "page-workflows",
            label: "Workflows",
            chord: "mod+3",
            group: "Pages",
        },
        ShortcutDef {
            id: "page-manager",
            label: "Models & manager",
            chord: "mod+4",
            group: "Pages",
        },
        ShortcutDef {
            id: "page-server",
            label: "Server",
            chord: "mod+5",
            group: "Pages",
        },
        ShortcutDef {
            id: "toggle-sidebar",
            label: "Toggle sidebar",
            chord: "mod+b",
            group: "General",
        },
        ShortcutDef {
            id: "tune-drawer",
            label: "All controls",
            chord: "mod+e",
            group: "Studio",
        },
        ShortcutDef {
            id: "panel-toggle",
            label: "Show or hide the Create panel",
            chord: "mod+.",
            group: "Studio",
        },
        ShortcutDef {
            id: "focus-prompt",
            label: "Write a prompt in the panel",
            chord: "/",
            group: "Studio",
        },
        ShortcutDef {
            id: "inspect",
            label: "Focus on the picture",
            chord: "h",
            group: "Studio",
        },
        ShortcutDef {
            id: "window-full-screen",
            label: "Window full screen",
            chord: WINDOW_FULL_SCREEN,
            group: "Studio",
        },
        ShortcutDef {
            id: "save",
            label: "Save",
            chord: "mod+s",
            group: "General",
        },
        ShortcutDef {
            id: "settings",
            label: "Settings",
            chord: "mod+,",
            group: "General",
        },
        ShortcutDef {
            id: "fullscreen",
            label: "Full screen image",
            chord: "mod+shift+f",
            group: "Studio",
        },
        ShortcutDef {
            id: "viewer-info",
            label: "Show or hide image details",
            chord: "i",
            group: "Studio",
        },
        ShortcutDef {
            id: "prompt-weight-up",
            label: "Increase prompt weight",
            chord: "mod+up",
            group: "Prompt",
        },
        ShortcutDef {
            id: "prompt-weight-down",
            label: "Decrease prompt weight",
            chord: "mod+down",
            group: "Prompt",
        },
        ShortcutDef {
            id: "prompt-history-prev",
            label: "Previous prompt",
            chord: "alt+up",
            group: "Prompt",
        },
        ShortcutDef {
            id: "prompt-history-next",
            label: "Next prompt",
            chord: "alt+down",
            group: "Prompt",
        },
        ShortcutDef {
            id: "chooser-pin",
            label: "Pin or unpin the focused workflow",
            chord: "p",
            group: "Workflow chooser",
        },
        ShortcutDef {
            id: "chooser-move-up",
            label: "Move a pinned workflow up",
            chord: "alt+up",
            group: "Workflow chooser",
        },
        ShortcutDef {
            id: "chooser-move-down",
            label: "Move a pinned workflow down",
            chord: "alt+down",
            group: "Workflow chooser",
        },
        ShortcutDef {
            id: "result-prev",
            label: "Previous result",
            chord: "left",
            group: "Studio",
        },
        ShortcutDef {
            id: "result-next",
            label: "Next result",
            chord: "right",
            group: "Studio",
        },
        ShortcutDef {
            id: "close-overlay",
            label: "Close overlay",
            chord: "esc",
            group: "General",
        },
        ShortcutDef {
            id: "shortcut-sheet",
            label: "Shortcut sheet",
            chord: "?",
            group: "General",
        },
    ];
    LIST
}

/// Render a portable chord for the current platform. `mod+enter` shows as `⌘↵` on macOS
/// and `Ctrl+↵` elsewhere.
pub fn format_chord(chord: &str) -> String {
    let mut out = String::new();
    for part in chord.split('+') {
        let piece = match part {
            "ctrl" => {
                if cfg!(target_os = "macos") {
                    "\u{2303}"
                } else {
                    "Ctrl+"
                }
            }
            "mod" => {
                if cfg!(target_os = "macos") {
                    "\u{2318}"
                } else {
                    "Ctrl+"
                }
            }
            "shift" => {
                if cfg!(target_os = "macos") {
                    "\u{21e7}"
                } else {
                    "Shift+"
                }
            }
            "alt" => {
                if cfg!(target_os = "macos") {
                    "\u{2325}"
                } else {
                    "Alt+"
                }
            }
            "enter" => "\u{21b5}",
            "up" => "\u{2191}",
            "down" => "\u{2193}",
            "left" => "\u{2190}",
            "right" => "\u{2192}",
            "esc" => "Esc",
            "space" => "Space",
            "tab" => "Tab",
            other => {
                if cfg!(target_os = "macos") {
                    // Plain key after symbols: uppercase it.
                    out.push_str(&other.to_uppercase());
                    continue;
                }
                out.push_str(&other.to_uppercase());
                continue;
            }
        };
        out.push_str(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_mod_for_the_platform() {
        let s = format_chord("mod+k");
        if cfg!(target_os = "macos") {
            assert_eq!(s, "\u{2318}K");
        } else {
            assert_eq!(s, "Ctrl+K");
        }
    }

    #[test]
    fn formats_mod_enter() {
        let s = format_chord("mod+enter");
        if cfg!(target_os = "macos") {
            assert_eq!(s, "\u{2318}\u{21b5}");
        } else {
            assert_eq!(s, "Ctrl+\u{21b5}");
        }
    }

    #[test]
    fn formats_mod_shift() {
        let s = format_chord("mod+shift+f");
        if cfg!(target_os = "macos") {
            assert_eq!(s, "\u{2318}\u{21e7}F");
        } else {
            assert_eq!(s, "Ctrl+Shift+F");
        }
    }

    #[test]
    fn formats_bare_keys() {
        assert_eq!(format_chord("esc"), "Esc");
        assert_eq!(format_chord("?"), "?");
        assert_eq!(format_chord("left"), "\u{2190}");
    }

    #[test]
    fn table_ids_are_unique() {
        let mut ids: Vec<&'static str> = all_shortcuts().iter().map(|d| d.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all_shortcuts().len());
    }

    #[test]
    fn copy_prompt_has_a_chord_of_its_own() {
        let copy = all_shortcuts().iter().find(|d| d.id == "take-copy-prompt").unwrap();
        assert_eq!(copy.chord, "mod+shift+c");
        let same: Vec<_> = all_shortcuts().iter().filter(|d| d.chord == copy.chord).collect();
        assert_eq!(same.len(), 1, "{same:?}");
        // Mod+C stays text copy in fields.
        assert!(all_shortcuts().iter().all(|d| d.chord != "mod+c"));
    }
}
