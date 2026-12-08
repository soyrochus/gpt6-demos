//! Publish the native client's pairing and connection status as an AT-SPI live region.
//! The bearer token and message history are deliberately absent from announcements.
use accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live, Node, NodeId, Role,
    Tree, TreeId, TreeUpdate,
};
use accesskit_unix::Adapter;
use std::sync::{Arc, Mutex};

const WINDOW: NodeId = NodeId(0);
const STATUS: NodeId = NodeId(1);
#[derive(Default, Clone)]
struct State(Arc<Mutex<String>>);
fn tree(value: &str) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_label("TinCanClub");
    root.set_children(vec![STATUS]);
    let mut status = Node::new(Role::Label);
    status.set_value(value);
    status.set_live(Live::Polite);
    TreeUpdate {
        nodes: vec![(WINDOW, root), (STATUS, status)],
        tree: Some(Tree::new(WINDOW)),
        tree_id: TreeId::ROOT,
        focus: WINDOW,
    }
}
impl ActivationHandler for State {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(&self.0.lock().unwrap()))
    }
}
struct ReadOnly;
impl ActionHandler for ReadOnly {
    fn do_action(&mut self, _: ActionRequest) {}
}
impl DeactivationHandler for ReadOnly {
    fn deactivate_accessibility(&mut self) {}
}

pub struct Announcements {
    state: State,
    pub adapter: Adapter,
}
impl Announcements {
    pub fn new() -> Self {
        let state = State::default();
        let adapter = Adapter::new(state.clone(), ReadOnly, ReadOnly);
        Self { state, adapter }
    }
    pub fn update(&mut self, value: String) {
        {
            let mut last = self.state.0.lock().unwrap();
            if *last == value {
                return;
            }
            last.clone_from(&value);
        }
        self.adapter.update_if_active(|| tree(&value));
    }
}
