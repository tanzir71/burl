use gpui::Window;

// Keyboard focus stays in the composer during block navigation and review.
// Keep both status nodes mounted, even while silent. Orca discards events
// from a node that was removed and reinserted with the same ID.
pub(crate) struct Reader {
    pub connected: bool,
    pub speak: bool,
    pub block: Option<String>,
    pub question: Option<String>,
}

impl Reader {
    pub fn new(w: &Window, active: bool) -> Self {
        let connected = w.is_a11y_active();
        Self {
            connected,
            speak: connected && active && w.is_window_active(),
            block: None,
            question: None,
        }
    }

    pub fn announce(self, tree: &mut gpui::A11ySubtreeBuilder) {
        use gpui::accesskit::{Live, Node};
        for (key, message, priority) in [
            ("block", self.block, Live::Polite),
            ("question", self.question, Live::Assertive),
        ] {
            let mut status = Node::new(gpui::Role::Status);
            if let Some(text) = message {
                status.set_label(text);
                status.set_live(priority);
            }
            tree.push_child(tree.synthetic_node_id(key), status);
        }
    }
}
