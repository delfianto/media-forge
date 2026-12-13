//! A deliberately small text input: focus, caret, insertion, deletion, and
//! horizontal navigation. It doesn't implement selection or IME composition;
//! it exists for paths, templates, and numeric fields.

use gpui::{Context, FocusHandle, KeyDownEvent, SharedString};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputOutcome {
    Changed,
    Committed,
    Ignored,
}

pub struct TextInput {
    pub value: String,
    pub focus: FocusHandle,
    pub placeholder: SharedString,
    pub caret: usize,
    pub mono: bool,
}

impl TextInput {
    pub fn new<T>(
        cx: &mut Context<T>,
        value: impl Into<String>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let value = value.into();
        let caret = value.len();
        Self {
            value,
            focus: cx.focus_handle(),
            placeholder: placeholder.into(),
            caret,
            mono: false,
        }
    }

    pub fn set_value(&mut self, value: impl Into<String>) {
        self.value = value.into();
        self.caret = self.value.len();
    }

    pub fn insert_str(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.value.insert_str(self.caret, text);
        self.caret += text.len();
    }

    pub fn handle_key(&mut self, event: &KeyDownEvent) -> InputOutcome {
        edit_key(&mut self.value, &mut self.caret, event)
    }
}

/// Applies one key event to a string/caret pair. Kept free of GPUI state so
/// the editing rules are unit-testable without a window.
pub fn edit_key(value: &mut String, caret: &mut usize, event: &KeyDownEvent) -> InputOutcome {
    match event.keystroke.key.as_str() {
        "backspace" => {
            if *caret == 0 {
                return InputOutcome::Ignored;
            }
            let previous = previous_boundary(value, *caret);
            value.replace_range(previous..*caret, "");
            *caret = previous;
            InputOutcome::Changed
        }
        "delete" => {
            if *caret >= value.len() {
                return InputOutcome::Ignored;
            }
            let next = next_boundary(value, *caret);
            value.replace_range(*caret..next, "");
            InputOutcome::Changed
        }
        "left" => {
            *caret = previous_boundary(value, *caret);
            InputOutcome::Changed
        }
        "right" => {
            *caret = next_boundary(value, *caret);
            InputOutcome::Changed
        }
        "home" => {
            *caret = 0;
            InputOutcome::Changed
        }
        "end" => {
            *caret = value.len();
            InputOutcome::Changed
        }
        "enter" => InputOutcome::Committed,
        "tab" | "escape" => InputOutcome::Ignored,
        _ => {
            let Some(mut character) = event.keystroke.key_char.clone() else {
                return InputOutcome::Ignored;
            };
            if event.keystroke.modifiers.control || event.keystroke.modifiers.platform {
                return InputOutcome::Ignored;
            }
            if character.chars().count() != 1 {
                return InputOutcome::Ignored;
            }
            if event.keystroke.modifiers.shift && character.chars().all(|c| c.is_ascii_lowercase())
            {
                character = character.to_uppercase();
            }
            value.insert_str(*caret, &character);
            *caret += character.len();
            InputOutcome::Changed
        }
    }
}

fn previous_boundary(value: &str, caret: usize) -> usize {
    value[..caret]
        .char_indices()
        .last()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(value: &str, caret: usize) -> usize {
    if caret >= value.len() {
        return value.len();
    }
    value[caret..]
        .char_indices()
        .nth(1)
        .map_or(value.len(), |(index, _)| caret + index)
}

#[cfg(test)]
mod tests {
    use super::{InputOutcome, edit_key};
    use gpui::{KeyDownEvent, Keystroke, Modifiers};

    fn key(name: &str, character: Option<&str>) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: name.to_owned(),
                key_char: character.map(str::to_owned),
            },
            is_held: false,
            prefer_character_input: true,
        }
    }

    #[test]
    fn typing_inserts_at_the_caret() {
        let mut value = String::new();
        let mut caret = 0;
        for (name, character) in [("a", "a"), ("b", "b"), ("c", "c")] {
            assert_eq!(
                edit_key(&mut value, &mut caret, &key(name, Some(character))),
                InputOutcome::Changed
            );
        }
        assert_eq!(value, "abc");
        assert_eq!(caret, 3);
    }

    #[test]
    fn enter_commits_and_tab_is_ignored() {
        let mut value = "x".to_owned();
        let mut caret = 1;
        assert_eq!(
            edit_key(&mut value, &mut caret, &key("enter", None)),
            InputOutcome::Committed
        );
        assert_eq!(
            edit_key(&mut value, &mut caret, &key("tab", None)),
            InputOutcome::Ignored
        );
        assert_eq!(value, "x");
    }

    #[test]
    fn backspace_and_delete_remove_around_the_caret() {
        let mut value = "abcd".to_owned();
        let mut caret = 2;
        assert_eq!(
            edit_key(&mut value, &mut caret, &key("backspace", None)),
            InputOutcome::Changed
        );
        assert_eq!(value, "acd");
        assert_eq!(caret, 1);
        assert_eq!(
            edit_key(&mut value, &mut caret, &key("delete", None)),
            InputOutcome::Changed
        );
        assert_eq!(value, "ad");
    }

    #[test]
    fn navigation_moves_by_character_boundaries() {
        let mut value = "a🦀b".to_owned();
        let mut caret = value.len();
        edit_key(&mut value, &mut caret, &key("left", None));
        assert_eq!(caret, "a🦀".len());
        edit_key(&mut value, &mut caret, &key("left", None));
        assert_eq!(caret, 1);
        edit_key(&mut value, &mut caret, &key("right", None));
        assert_eq!(caret, "a🦀".len());
        edit_key(&mut value, &mut caret, &key("home", None));
        assert_eq!(caret, 0);
        edit_key(&mut value, &mut caret, &key("end", None));
        assert_eq!(caret, value.len());
    }

    #[test]
    fn control_shortcuts_do_not_insert_text() {
        let mut value = String::new();
        let mut caret = 0;
        let mut event = key("v", Some("v"));
        event.keystroke.modifiers.control = true;
        assert_eq!(
            edit_key(&mut value, &mut caret, &event),
            InputOutcome::Ignored
        );
        assert_eq!(value, String::new());
    }
}
