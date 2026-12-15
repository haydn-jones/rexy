use super::*;
use eframe::egui::{Color32, CornerRadius, Pos2, Shape, ViewportId, ViewportInfo};

const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(400.0, 300.0));

fn input(maximized: bool, events: Vec<egui::Event>) -> egui::RawInput {
    let mut input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
    input.viewports.insert(
        ViewportId::ROOT,
        ViewportInfo { maximized: Some(maximized), ..Default::default() },
    );
    input
}

fn draw(
    ctx: &egui::Context,
    maximized: bool,
    framed: bool,
    events: Vec<egui::Event>,
) -> (Vec<egui::epaint::RectShape>, CursorIcon, Vec<ViewportCommand>) {
    let output = ctx.run_ui(input(maximized, events), |ui| {
        ground(ui, Color32::BLACK, framed);
        edges(ui, framed);
    });
    let rects = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(rect) => Some(rect.clone()),
            _ => None,
        })
        .collect();
    let cursor = output.platform_output.cursor_icon;
    let commands = output.viewport_output[&ViewportId::ROOT].commands.clone();
    output.drop_without_applying_deltas();
    (rects, cursor, commands)
}

#[test]
fn a_framed_window_rounds_its_ground_and_outlines_it() {
    let ctx = egui::Context::default();
    let (drawn, _, _) = draw(&ctx, false, true, vec![]);
    let round = CornerRadius::same(CARD_RADIUS + GUTTER as u8);
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn[0].corner_radius, round);
    assert_eq!(drawn[0].fill, Color32::BLACK);
    assert_eq!(drawn[1].corner_radius, round);
    assert_eq!(drawn[1].stroke, Stroke::new(1.0, EDGE_LINE));
}

#[test]
fn leaving_the_frame_to_the_desktop_squares_the_ground_and_drops_its_line() {
    let ctx = egui::Context::default();
    let edge = egui::pos2(1.0, SCREEN.center().y);
    let (drawn, _, _) = draw(&ctx, false, false, vec![]);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].corner_radius, CornerRadius::ZERO);
    assert_eq!(drawn[0].fill, Color32::BLACK);
    // Floating edges can still be dragged to size the window.
    let (_, cursor, _) = draw(&ctx, false, false, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(cursor, CursorIcon::ResizeHorizontal);
    let press = egui::Event::PointerButton {
        pos: edge,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    let (_, _, commands) = draw(&ctx, false, false, vec![press]);
    assert!(commands.contains(&ViewportCommand::BeginResize(ResizeDirection::West)));
}

#[test]
fn a_maximized_window_has_square_corners_and_no_edge_handles() {
    let ctx = egui::Context::default();
    let edge = egui::pos2(1.0, SCREEN.center().y);
    draw(&ctx, true, true, vec![]);
    let (drawn, cursor, _) = draw(&ctx, true, true, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].corner_radius, CornerRadius::ZERO);
    assert_eq!(cursor, CursorIcon::Default);
}
