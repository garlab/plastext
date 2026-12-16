use super::*;
use gpui::{Bounds, EntityId, ScrollHandle, WeakEntity, anchored, point, size};

#[cfg(test)]
mod tests;

/// Identify the live view, since a preview can be replaced while dragging.
#[derive(Clone)]
pub(super) struct DraggedTab {
    workspace: WeakEntity<Workspace>,
    pane: usize,
    pub(super) view: EntityId,
    title: SharedString,
}

pub(super) struct TabPreview {
    drag: DraggedTab,
    hovered_bar: Option<ScrollHandle>,
    _cancel: Subscription,
    _scroll: gpui::Task<()>,
}

struct DropTarget {
    source: usize,
    pane: usize,
    /// Insertion boundary before the source is removed.
    slot: usize,
    marker: Bounds<Pixels>,
}

impl DraggedTab {
    pub(super) fn new(
        pane: usize,
        tab: &Tab,
        title: SharedString,
        cx: &Context<Workspace>,
    ) -> Self {
        Self {
            workspace: cx.weak_entity(),
            pane,
            view: tab.view.to_any().entity_id(),
            title,
        }
    }

    pub(super) fn start(
        &self,
        _: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<TabPreview> {
        cx.new(|cx: &mut Context<TabPreview>| {
            // Escape is also bound by the editor. Intercept it only for the
            // lifetime of this drag, before the editor can clear a selection.
            let cancel = cx.intercept_keystrokes(|event, window, cx| {
                if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                    cx.stop_propagation();
                }
            });
            let scroll = cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(16))
                        .await;
                    if this.update_in(cx, TabPreview::scroll_at_edge).is_err() {
                        break;
                    }
                }
            });
            TabPreview {
                drag: self.clone(),
                hovered_bar: None,
                _cancel: cancel,
                _scroll: scroll,
            }
        })
    }

    /// Use the same measured tab edges for the insertion line and the drop.
    fn target(&self, workspace: &Workspace, position: Point<Pixels>) -> Option<DropTarget> {
        let (source, tab) = workspace
            .panes
            .get(&self.pane)?
            .tabs
            .iter()
            .enumerate()
            .find(|(_, tab)| tab.view.to_any().entity_id() == self.view)?;
        let (&id, pane) = workspace
            .panes
            .iter()
            .find(|(_, pane)| pane.tab_scroll.bounds().contains(&position))?;
        // Never discard one of two independent views of the same file.
        if id != self.pane && pane.tabs.iter().any(|other| other.path == tab.path) {
            return None;
        }
        let scroll = &pane.tab_scroll;
        let bar = scroll.bounds();
        let x = position.x - scroll.offset().x;
        // At the exact midpoint, insert on the far side in the drag direction.
        let slot = (0..pane.tabs.len())
            .find(|&i| {
                scroll.bounds_for_item(i).is_some_and(|b| {
                    x < b.center().x || (x == b.center().x && id == self.pane && i < source)
                })
            })
            .unwrap_or(pane.tabs.len());
        let edge = if slot == 0 {
            bar.left()
        } else {
            scroll.bounds_for_item(slot - 1)?.right()
        };
        let left = (edge + scroll.offset().x - px(1.))
            .min(bar.right() - px(2.))
            .max(bar.left());
        Some(DropTarget {
            source,
            pane: id,
            slot,
            marker: Bounds::new(point(left, bar.top()), size(px(2.), bar.size.height)),
        })
    }
}

impl Render for TabPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(window, cx);
        let position = window.mouse_position();
        let workspace = self.drag.workspace.upgrade();
        let workspace = workspace.as_ref().map(|w| w.read(cx));
        let target = workspace.and_then(|ws| self.drag.target(ws, position));
        self.hovered_bar = workspace
            .zip(target.as_ref())
            .map(|(ws, target)| ws.panes[&target.pane].tab_scroll.clone());
        let label = div()
            .debug_selector(|| "tab-drag-label".into())
            .flex()
            .items_center()
            .max_w(px(320.))
            .h(px(TAB_BAR_HEIGHT))
            .px_3()
            .rounded_sm()
            .shadow_md()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .text_color(theme.text)
            .child(div().truncate().child(self.drag.title.clone()));
        div()
            .child(
                anchored()
                    .position(position + point(px(10.), px(18.)))
                    .snap_to_window_with_margin(px(4.))
                    .child(label),
            )
            .children(target.map(|target| {
                anchored().position(target.marker.origin).child(
                    div()
                        .debug_selector(|| "tab-drag-marker".into())
                        .w(target.marker.size.width)
                        .h(target.marker.size.height)
                        .bg(theme.syntax(plastext_syntax::Highlight::Link)),
                )
            }))
    }
}

impl TabPreview {
    /// Keep scrolling even when the pointer is stationary near a clipped edge.
    fn scroll_at_edge(&mut self, window: &mut Window, _: &mut Context<Self>) {
        let Some(scroll) = &self.hovered_bar else {
            return;
        };
        let bar = scroll.bounds();
        let position = window.mouse_position();
        if !bar.contains(&position) {
            return;
        }
        let x = position.x;
        let margin = px(24.).min(bar.size.width / 3.);
        let step = if x < bar.left() + margin {
            px(7.)
        } else if x > bar.right() - margin {
            px(-7.)
        } else {
            return;
        };
        let offset = scroll.offset();
        let next = (offset.x + step).clamp(-scroll.max_offset().width, px(0.));
        if next != offset.x {
            scroll.set_offset(point(next, offset.y));
            window.refresh();
        }
    }
}

impl Workspace {
    pub(super) fn drop_tab(
        &mut self,
        drag: &DraggedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.workspace.entity_id() != cx.entity_id() {
            return;
        }
        let Some(target) = drag.target(self, window.mouse_position()) else {
            return;
        };
        let same_pane = drag.pane == target.pane;
        let index = target.slot - usize::from(same_pane && target.slot > target.source);
        if same_pane && index == target.source {
            return;
        }
        let source = self.panes.get_mut(&drag.pane).unwrap();
        let mut tab = source.take_tab(target.source);
        tab.preview = false;
        if !same_pane {
            if let Some(active) = source.active {
                source.tab_scroll.scroll_to_item(active);
                self.load_session_tab(drag.pane, active, false, window, cx);
            } else if !source.opening.is_pending() && self.layout.remove(drag.pane) {
                self.panes.remove(&drag.pane);
            }
        }
        let dest = self.panes.get_mut(&target.pane).unwrap();
        dest.opening.select();
        dest.opening.cancel(&tab.path);
        dest.tabs.insert(index, tab);
        self.activate(target.pane, index, window, cx);
    }
}
