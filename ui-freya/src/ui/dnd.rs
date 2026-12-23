//! Reordering the sidebar with the mouse, as `src/sync/profiles.ts` does it.

use std::collections::HashMap;

use freya::prelude::*;

use crate::worker::Profile;

/// Distance the pointer travels before a press becomes a drag.
pub const THRESHOLD: f64 = 4.;

/// Paths as the sidebar shows them: folders sorted by name, then the root (`None`).
pub type Layout = Vec<(Option<String>, Vec<String>)>;

/// Areas reported by the sidebar, to find what is under the pointer.
#[derive(PartialEq, Eq, Hash)]
pub enum Zone {
    List,
    Folder(String),
    Row(String),
}

pub type Zones = HashMap<Zone, Area>;

#[derive(Clone)]
pub struct Drag {
    pub path: String,
    /// Where the button went down, and where the pointer is now.
    pub from: CursorPoint,
    pub at: CursorPoint,
    pub moving: bool,
    pub start: Layout,
    pub layout: Layout,
}

pub fn layout_of(profiles: &[Profile]) -> Layout {
    let mut folders: Vec<&str> = profiles.iter().filter_map(|p| p.group.as_deref()).collect();
    folders.sort_unstable_by_key(|g| (g.to_lowercase(), *g));
    folders.dedup();
    folders
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|folder| {
            let paths = profiles
                .iter()
                .filter(|p| p.group.as_deref() == folder)
                .map(|p| p.path.clone())
                .collect();
            (folder.map(str::to_string), paths)
        })
        .collect()
}

/// Moves `path` into `folder`, before `before` or at the end.
pub fn move_to(layout: &mut Layout, path: &str, folder: Option<&str>, before: Option<&str>) {
    for (name, paths) in layout {
        paths.retain(|p| p != path);
        if name.as_deref() == folder {
            let index = paths
                .iter()
                .position(|p| Some(p.as_str()) == before)
                .unwrap_or(paths.len());
            paths.insert(index, path.to_string());
        }
    }
}

pub fn order(layout: &Layout) -> Vec<String> {
    layout.iter().flat_map(|(_, paths)| paths.clone()).collect()
}

pub fn folder_of(layout: &Layout, path: &str) -> Option<String> {
    layout
        .iter()
        .find(|(_, paths)| paths.iter().any(|p| p == path))
        .and_then(|(folder, _)| folder.clone())
}

/// Puts the dragged row where the pointer is. Outside the list, it stays where it was.
pub fn follow(drag: &mut Drag, zones: &Zones) {
    let at = drag.at;
    let inside = |area: &Area| {
        at.x >= area.min_x() as f64
            && at.x < area.max_x() as f64
            && at.y >= area.min_y() as f64
            && at.y < area.max_y() as f64
    };
    if !zones.get(&Zone::List).is_some_and(inside) {
        return;
    }
    let folder = drag
        .layout
        .iter()
        .filter_map(|(folder, _)| folder.clone())
        .find(|name| zones.get(&Zone::Folder(name.clone())).is_some_and(inside));
    let before = drag
        .layout
        .iter()
        .find(|(name, _)| *name == folder)
        .and_then(|(_, paths)| {
            paths.iter().filter(|p| **p != drag.path).find(|p| {
                zones
                    .get(&Zone::Row((*p).clone()))
                    .is_some_and(|row| at.y < (row.min_y() + row.height() / 2.) as f64)
            })
        })
        .cloned();
    move_to(
        &mut drag.layout,
        &drag.path,
        folder.as_deref(),
        before.as_deref(),
    );
}

#[cfg(test)]
mod tests {
    use super::{folder_of, move_to, order, Layout};

    #[test]
    fn moves_within_and_across_folders() {
        let s = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let mut layout: Layout = vec![(Some("Work".into()), s(&["a"])), (None, s(&["b", "c"]))];
        move_to(&mut layout, "c", None, Some("b"));
        assert_eq!(order(&layout), s(&["a", "c", "b"]));
        move_to(&mut layout, "b", Some("Work"), Some("a"));
        assert_eq!(order(&layout), s(&["b", "a", "c"]));
        assert_eq!(folder_of(&layout, "b").as_deref(), Some("Work"));
        move_to(&mut layout, "b", None, None);
        assert_eq!(order(&layout), s(&["a", "c", "b"]));
        assert_eq!(folder_of(&layout, "b"), None);
    }
}
