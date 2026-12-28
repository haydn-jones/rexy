use super::*;
use crate::ui::{keys, rows};
use egui::{Event, Key, Modifiers, pos2, vec2};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn bands_are_measured_independently_and_corners_go_to_the_sides() {
    assert_eq!([150.0, 240.0, 300.0, 320.0, 600.0].map(band), [50.0, 80.0, 80.0, 80.0, 150.0]);
    let card = rect(20.0, 10.0, 400.0, 180.0);
    let zone = |x, y| Zone::at(card, pos2(x, y));
    for y in [10.0, 100.0, 190.0] {
        assert_eq!(zone(119.0, y), Zone::Left);
        assert_eq!(zone(321.0, y), Zone::Right);
    }
    for x in [120.0, 220.0, 320.0] {
        assert_eq!(zone(x, 69.0), Zone::Top);
        assert_eq!(zone(x, 70.0), Zone::Center);
        assert_eq!(zone(x, 130.0), Zone::Center);
        assert_eq!(zone(x, 131.0), Zone::Bottom);
    }
}

#[test]
fn the_indicator_reaches_the_middle_and_stays_four_points_from_the_edges() {
    let card = rect(10.0, 20.0, 500.0, 300.0);
    assert_eq!(Zone::Center.indicator(card), rect(14.0, 24.0, 492.0, 292.0));
    assert_eq!(Zone::Left.indicator(card), rect(14.0, 24.0, 246.0, 292.0));
    assert_eq!(Zone::Right.indicator(card), rect(260.0, 24.0, 246.0, 292.0));
    assert_eq!(Zone::Top.indicator(card), rect(14.0, 24.0, 492.0, 146.0));
    assert_eq!(Zone::Bottom.indicator(card), rect(14.0, 170.0, 492.0, 146.0));
    for zone in [Zone::Center, Zone::Left, Zone::Right, Zone::Top, Zone::Bottom] {
        assert_eq!(zone.indicator(rect(0.0, 0.0, 7.0, 5.0)).size(), Vec2::ZERO);
    }
}

#[test]
fn the_middle_swaps_and_each_edge_moves_the_pane_to_that_side() {
    let action = |zone: Zone| zone.action("a".into(), "b".into());
    assert!(
        matches!(action(Zone::Center), Action::Swap { pane, with } if pane == "a" && with == "b")
    );
    for (zone, step) in [
        (Zone::Left, [-1.0, 0.0]),
        (Zone::Right, [1.0, 0.0]),
        (Zone::Top, [0.0, -1.0]),
        (Zone::Bottom, [0.0, 1.0]),
    ] {
        assert!(matches!(action(zone), Action::MoveBeside { pane, anchor, toward }
            if pane == "a" && anchor == "b" && toward == step));
    }
}

fn carried() -> Carried {
    let from = rows::Target { server: 1, session: "s".into(), tab: Some("t".into()) };
    Carried { from, pane: "a".into() }
}

fn pane(id: &str, layer: Option<&str>) -> Pane {
    Pane { id: id.into(), float: layer.map(str::to_owned), ..Pane::default() }
}

fn hit<'a>(
    tab: &'a Tab,
    cards: &[[Rect; 2]],
    at: Pos2,
    connected: bool,
) -> Option<(&'a str, Zone)> {
    let ctx = egui::Context::default();
    DragAndDrop::set_payload(&ctx, carried());
    let input = egui::RawInput { events: vec![Event::PointerMoved(at)], ..Default::default() };
    let mut found = None;
    let output = ctx.run_ui(input, |ui| {
        found = target(ui, connected, tab, cards, &layers(tab, cards));
    });
    output.drop_without_applying_deltas();
    found.map(|target| (target.pane.id.as_str(), target.zone))
}

#[test]
fn only_another_displayed_card_in_a_connected_unzoomed_tab_takes_a_drop() {
    let mut tab = Tab { panes: vec![pane("a", None), pane("b", None)], ..Tab::default() };
    let left = rect(0.0, 0.0, 200.0, 300.0);
    let right = rect(210.0, 0.0, 200.0, 300.0);
    let cards = [[left, right], [right, left]];
    assert_eq!(hit(&tab, &cards, right.center(), true), Some(("b", Zone::Center)));
    assert_eq!(hit(&tab, &cards, left.center(), true), None);
    assert_eq!(hit(&tab, &cards, pos2(205.0, 20.0), true), None);
    assert_eq!(hit(&tab, &cards, right.center(), false), None);
    tab.zoomed = true;
    assert_eq!(hit(&tab, &cards, right.center(), true), None);
}

#[test]
fn a_foreground_area_blocks_drops_on_the_card_beneath_it() {
    let tab = Tab { panes: vec![pane("a", None), pane("b", None)], ..Tab::default() };
    let card = rect(210.0, 0.0, 200.0, 300.0);
    let cards = [[Rect::NOTHING; 2], [card; 2]];
    let ctx = egui::Context::default();
    let overlay = |ui: &egui::Ui| {
        egui::Area::new(egui::Id::unique("overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(card.min)
            .show(ui.ctx(), |ui| ui.set_min_size(card.size()));
    };
    let output = ctx.run_ui(egui::RawInput::default(), |ui| overlay(ui));
    output.drop_without_applying_deltas();
    DragAndDrop::set_payload(&ctx, carried());
    let input =
        egui::RawInput { events: vec![Event::PointerMoved(card.center())], ..Default::default() };
    let output = ctx.run_ui(input, |ui| {
        assert!(target(ui, true, &tab, &cards, &[]).is_some());
        overlay(ui);
        assert!(target(ui, true, &tab, &cards, &[]).is_none());
    });
    output.drop_without_applying_deltas();
}

#[test]
fn the_front_float_covers_everything_behind_it_even_between_its_panes() {
    let layer = |id: &str| Float { id: id.into(), ..Float::default() };
    let mut tab = Tab {
        panes: vec![
            pane("a", None),
            pane("b", None),
            pane("c", Some("back")),
            pane("d", Some("front")),
            pane("e", Some("front")),
        ],
        floats: vec![layer("back"), layer("front")],
        ..Tab::default()
    };
    let mut cards = vec![
        rect(0.0, 0.0, 100.0, 500.0),
        rect(110.0, 0.0, 500.0, 500.0),
        rect(150.0, 70.0, 400.0, 350.0),
        rect(200.0, 100.0, 150.0, 180.0),
        rect(360.0, 100.0, 150.0, 180.0),
    ]
    .into_iter()
    .map(|card| [card, Rect::NOTHING])
    .collect::<Vec<_>>();
    let over = |x, y| hit(&tab, &cards, pos2(x, y), true);
    assert_eq!(over(120.0, 100.0), Some(("b", Zone::Left)));
    assert_eq!(over(160.0, 100.0), Some(("c", Zone::Left)));
    assert_eq!(over(205.0, 180.0), Some(("d", Zone::Left)));
    assert_eq!(over(340.0, 180.0), Some(("d", Zone::Right)));
    assert_eq!(over(435.0, 105.0), Some(("e", Zone::Top)));
    assert_eq!(over(435.0, 275.0), Some(("e", Zone::Bottom)));
    assert_eq!(over(275.0, 180.0), None);
    assert_eq!(over(355.0, 110.0), None);
    tab.floats[1].away = true;
    assert_eq!(hit(&tab, &cards, pos2(355.0, 110.0), true), Some(("c", Zone::Top)));
    tab.panes.remove(1);
    cards.remove(1);
    assert_eq!(hit(&tab, &cards, pos2(355.0, 110.0), true), None);
}

#[test]
fn a_drag_survives_zoom_but_not_a_change_of_server_session_tab_or_source() {
    let ctx = egui::Context::default();
    let tab = Tab { id: "t".into(), zoomed: true, panes: vec![pane("a", None)], ..Tab::default() };
    let valid = |server, session: &str, tab: Option<&Tab>| {
        let view = View { selected_session: Some(session.into()), ..View::default() };
        DragAndDrop::set_payload(&ctx, carried());
        validate(&ctx, server, &view, tab);
        DragAndDrop::has_payload_of_type::<Carried>(&ctx)
    };
    assert!(valid(1, "s", Some(&tab)));
    assert!(!valid(0, "s", Some(&tab)));
    assert!(!valid(1, "other", Some(&tab)));
    assert!(!valid(1, "s", None));
    assert!(!valid(1, "s", Some(&Tab { id: "other".into(), ..tab.clone() })));
    assert!(!valid(1, "s", Some(&Tab { panes: vec![], ..tab.clone() })));
    let mut tab = Tab {
        panes: vec![pane("a", Some("f"))],
        floats: vec![Float { id: "f".into(), ..Float::default() }],
        ..tab
    };
    assert!(valid(1, "s", Some(&tab)));
    tab.zoomed = false;
    assert!(!valid(1, "s", Some(&tab)));
}

fn escape(pressed: bool, repeat: bool) -> Event {
    Event::Key { key: Key::Escape, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE }
}

#[test]
fn losing_focus_ends_escape_suppression_even_without_key_up() {
    let ctx = egui::Context::default();
    DragAndDrop::set_payload(&ctx, carried());
    let mut held = false;
    let mut events = vec![escape(true, false), Event::WindowFocused(false)];
    keys::cancel_drag(&ctx, &mut events, &mut held);
    assert!(!held);
    assert_eq!(events, [Event::WindowFocused(false)]);
    let next = vec![Event::WindowFocused(true), escape(true, false), escape(false, false)];
    let mut events = next.clone();
    keys::cancel_drag(&ctx, &mut events, &mut held);
    assert_eq!(events, next);
}

#[test]
fn escape_cancels_before_a_drop_and_stays_out_of_the_terminal_through_key_up() {
    let ctx = egui::Context::default();
    DragAndDrop::set_payload(&ctx, carried());
    let release = Event::PointerButton {
        pos: pos2(100.0, 100.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    };
    let mut held = false;
    let mut events = vec![release.clone(), escape(true, false)];
    keys::cancel_drag(&ctx, &mut events, &mut held);
    assert!(!DragAndDrop::has_any_payload(&ctx));
    assert_eq!(events, [release]);
    let mut events = vec![escape(true, true), escape(false, false), escape(true, false)];
    keys::cancel_drag(&ctx, &mut events, &mut held);
    assert_eq!(events, [escape(true, false)]);
}
