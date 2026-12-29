use eframe::egui::{self, DragAndDrop, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::{
    App,
    rows::Carried,
    style::{CARD_RADIUS, tints},
};
use crate::model::{Action, Float, Pane, Tab, View};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

fn band(size: f32) -> f32 {
    (size / 3.0).min(80.0_f32.max(size / 4.0))
}

impl Zone {
    fn at(card: Rect, pointer: Pos2) -> Self {
        let at = pointer - card.min;
        let (width, height) = (card.width(), card.height());
        let (x, y) = (band(width), band(height));
        if at.x < x {
            Self::Left
        } else if at.x > width - x {
            Self::Right
        } else if at.y < y {
            Self::Top
        } else if at.y > height - y {
            Self::Bottom
        } else {
            Self::Center
        }
    }

    fn indicator(self, card: Rect) -> Rect {
        let inset = card.shrink(4.0);
        let mid = card.center();
        let rect = match self {
            Self::Left => inset.with_max_x(mid.x),
            Self::Right => inset.with_min_x(mid.x),
            Self::Top => inset.with_max_y(mid.y),
            Self::Bottom => inset.with_min_y(mid.y),
            Self::Center => inset,
        };
        Rect::from_min_size(rect.min, rect.size().max(Vec2::ZERO))
    }

    fn action(self, pane: String, anchor: String) -> Action {
        let toward = match self {
            Self::Left => [-1.0, 0.0],
            Self::Right => [1.0, 0.0],
            Self::Top => [0.0, -1.0],
            Self::Bottom => [0.0, 1.0],
            Self::Center => return Action::Swap { pane, with: anchor },
        };
        Action::MoveBeside { pane, anchor, toward }
    }
}

pub(super) fn validate(ctx: &egui::Context, server: usize, view: &View, tab: Option<&Tab>) {
    let Some(carried) = DragAndDrop::payload::<Carried>(ctx) else {
        return;
    };
    let from = &carried.from;
    if from.server != server
        || Some(&from.session) != view.selected_session.as_ref()
        || from.tab.as_ref() != tab.map(|tab| &tab.id)
        || !tab.is_some_and(|tab| {
            tab.panes.iter().any(|pane| pane.id == carried.pane && tab.layer(pane).is_none())
        })
    {
        DragAndDrop::clear_payload(ctx);
    }
}

pub(super) fn layers<'a>(tab: &'a Tab, cards: &[[Rect; 2]]) -> Vec<(&'a Float, Rect)> {
    tab.floating()
        .filter_map(|float| {
            let held = tab
                .panes
                .iter()
                .zip(cards)
                .filter(|(pane, _)| pane.float.as_ref() == Some(&float.id));
            let round = held.map(|(_, [card, _])| *card).reduce(Rect::union)?;
            Some((float, round))
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pane: &'a Pane,
    card: Rect,
    zone: Zone,
}

pub(super) fn target<'a>(
    ui: &egui::Ui,
    connected: bool,
    tab: &'a Tab,
    cards: &[[Rect; 2]],
    floats: &[(&Float, Rect)],
) -> Option<Target<'a>> {
    let carried = DragAndDrop::payload::<Carried>(ui.ctx())?;
    (connected && !tab.zoomed).then_some(())?;
    let at = ui.input(|i| i.pointer.latest_pos())?;
    (ui.ctx().layer_id_at(at) == Some(ui.layer_id())).then_some(())?;
    let front = floats.iter().rev().find(|(_, round)| round.contains(at));
    let layer = front.map(|(float, _)| &float.id);
    let mut panes = tab.panes.iter().zip(cards);
    let (pane, [card, _]) =
        panes.rfind(|(pane, [card, _])| pane.float.as_ref() == layer && card.contains(at))?;
    if pane.id == carried.pane {
        return None;
    }
    let zone = Zone::at(*card, at);
    if layer.is_some() && (zone == Zone::Center || tab.tiled().nth(1).is_none()) {
        return None;
    }
    Some(Target { pane, card: *card, zone })
}

impl App {
    pub(super) fn pane_drop(
        &mut self,
        ui: &egui::Ui,
        target: Option<Target<'_>>,
        layer: Option<&Float>,
    ) {
        let Some(target) = target.filter(|t| t.pane.float.as_ref() == layer.map(|f| &f.id)) else {
            return;
        };
        if ui.input(|i| i.pointer.any_released()) {
            if let Some(carried) = DragAndDrop::take_payload::<Carried>(ui.ctx()) {
                self.send(target.zone.action(carried.pane.clone(), target.pane.id.clone()));
            }
            return;
        }
        let accent = tints(ui.ctx()).accent;
        ui.painter().rect(
            target.zone.indicator(target.card),
            CARD_RADIUS.saturating_sub(2),
            accent.gamma_multiply(0.25),
            Stroke::new(2.0, accent),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui_drop.rs"]
mod tests;
