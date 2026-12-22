//! 화면 배치. 모양은 `src/layout.ts`의 `Node`와 같다.

use serde::{Deserialize, Serialize};

/// `src/layout.ts`의 `MAX_PANES`와 같다.
const MAX_PANES: usize = 8;
/// `src/layout.ts`의 `MIN_RATIO`와 같다.
const MIN_RATIO: f64 = 0.15;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    Row,
    Col,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Node {
    Pane {
        session: Option<String>,
    },
    Split {
        dir: Dir,
        ratio: f64,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedLayout {
    pub id: String,
    pub name: String,
    pub tree: Node,
}

impl Node {
    /// 패널 번호 순서(첫째 쪽 먼저, 깊이 우선)의 세션. 빈 패널은 `None`.
    pub fn pane_sessions(&self) -> Vec<Option<String>> {
        match self {
            Node::Pane { session } => vec![session.clone()],
            Node::Split { first, second, .. } => {
                let mut all = first.pane_sessions();
                all.extend(second.pane_sessions());
                all
            }
        }
    }

    /// 화면이 그릴 수 있는 배치인지 확인한다.
    pub fn check(&self) -> Result<(), String> {
        fn panes(node: &Node) -> Option<usize> {
            match node {
                Node::Pane { .. } => Some(1),
                Node::Split {
                    ratio,
                    first,
                    second,
                    ..
                } => (MIN_RATIO..=1.0 - MIN_RATIO)
                    .contains(ratio)
                    .then(|| Some(panes(first)? + panes(second)?))
                    .flatten(),
            }
        }
        match panes(self) {
            Some(count) if count <= MAX_PANES => Ok(()),
            _ => Err("저장할 수 없는 화면 배치예요".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(s: Option<&str>) -> Node {
        Node::Pane { session: s.map(String::from) }
    }

    fn split(first: Node, second: Node) -> Node {
        Node::Split { dir: Dir::Row, ratio: 0.5, first: Box::new(first), second: Box::new(second) }
    }

    #[test]
    fn up_to_eight_panes_can_be_saved() {
        let tree = |n: usize| (1..n).fold(pane(None), |t, _| split(t, pane(None)));
        assert!(tree(8).check().is_ok());
        assert!(tree(9).check().is_err());
    }

    /// 화면(`src/layout.ts`의 `leaves`)과 같은 순서: 첫째 쪽을 먼저, 깊이 우선.
    #[test]
    fn pane_sessions_follow_the_screens_leaf_order_including_empty_panes() {
        let tree = split(split(pane(Some("a")), pane(None)), split(pane(Some("c")), pane(Some("d"))));
        assert_eq!(
            tree.pane_sessions(),
            vec![Some("a".to_string()), None, Some("c".to_string()), Some("d".to_string())]
        );
        assert_eq!(pane(Some("x")).pane_sessions(), vec![Some("x".to_string())]);
    }
}
