//! What the files shared with the Windows app need of the window: a way to say there's news, and
//! the text in a field, which here Kotlin keeps.

use std::sync::Arc;

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, Default)]
pub struct TextEdit {
    pub text: String,
}

impl TextEdit {
    pub fn new(text: impl Into<String>) -> TextEdit {
        TextEdit { text: text.into() }
    }

    pub fn replace_text(&mut self, text: &str) {
        self.text = text.into();
    }
}
