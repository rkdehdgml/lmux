//! 화면 배치. 모양은 `src/layout.ts`의 `Node`와 같다.

use serde::{Deserialize, Serialize};

/// 화면은 패널 수를 막지 않고 크기로만 막는다(D153). 여기 두 값은 망가진 파일을 거르는 안전선이다.
/// 최소 크기(160×110)로 4K 화면을 가득 채워도 512개를 넘지 않는다.
const MAX_PANES: usize = 512;
/// serde_json이 읽을 수 있는 깊이(128)보다 얕게 둔다.
const MAX_DEPTH: usize = 64;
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
        /// 패널 수. 비율이나 깊이가 벗어나면 `None`.
        fn panes(node: &Node, depth: usize) -> Option<usize> {
            match node {
                Node::Pane { .. } => Some(1),
                Node::Split { ratio, first, second, .. } => {
                    if depth == 0 || !(MIN_RATIO..=1.0 - MIN_RATIO).contains(ratio) {
                        return None;
                    }
                    Some(panes(first, depth - 1)? + panes(second, depth - 1)?)
                }
            }
        }
        match panes(self, MAX_DEPTH) {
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

    /// 화면은 칸 크기로만 막으므로 여기서는 망가진 파일만 거른다.
    #[test]
    fn many_panes_can_be_saved_but_absurd_trees_cannot() {
        let chain = |n: usize| (1..n).fold(pane(None), |t, _| split(t, pane(None)));
        fn full(depth: usize) -> Node {
            if depth == 0 { pane(None) } else { split(full(depth - 1), full(depth - 1)) }
        }
        assert!(chain(9).check().is_ok());
        assert!(chain(MAX_DEPTH + 1).check().is_ok());
        assert!(chain(MAX_DEPTH + 2).check().is_err());
        assert!(full(9).check().is_ok()); // 512칸
        assert!(full(10).check().is_err());
    }

    /// 허용한 가장 깊은 배치도 저장했다가 그대로 읽힌다(serde_json의 재귀 한도 128보다 얕다).
    #[test]
    fn the_deepest_allowed_tree_survives_a_save_and_load() {
        let deep = (0..MAX_DEPTH).fold(pane(Some("a")), |t, _| split(t, pane(None)));
        let text = serde_json::to_string(&deep).unwrap();
        assert_eq!(serde_json::from_str::<Node>(&text).unwrap(), deep);
        assert!(deep.check().is_ok());
    }

    #[test]
    fn a_ratio_outside_the_range_is_refused_at_any_depth() {
        let bad = Node::Split { dir: Dir::Col, ratio: 0.05, first: Box::new(pane(None)), second: Box::new(pane(None)) };
        assert!(bad.check().is_err());
        assert!(split(pane(None), bad).check().is_err());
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
