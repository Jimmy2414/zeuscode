use zeus_app::model::zoom::{code_zoom, map_zoom, Zoom, CODE_DEFAULT, CODE_MAX, CODE_MIN, MAP_MAX, MAP_MIN};

#[test]
fn code_zoom_steps_by_one_and_clamps() {
    assert_eq!(code_zoom(14., Zoom::In), 15.);
    assert_eq!(code_zoom(14., Zoom::Out), 13.);
    assert_eq!(code_zoom(CODE_MAX, Zoom::In), CODE_MAX);
    assert_eq!(code_zoom(CODE_MIN, Zoom::Out), CODE_MIN);
    assert_eq!(code_zoom(22., Zoom::Reset), CODE_DEFAULT);
}

#[test]
fn map_zoom_multiplies_and_clamps() {
    assert!((map_zoom(1.0, Zoom::In) - 1.1).abs() < 1e-4);
    assert!((map_zoom(1.0, Zoom::Out) - 1.0 / 1.1).abs() < 1e-4);
    assert_eq!(map_zoom(MAP_MAX, Zoom::In), MAP_MAX);
    assert_eq!(map_zoom(MAP_MIN, Zoom::Out), MAP_MIN);
    assert_eq!(map_zoom(1.7, Zoom::Reset), 1.0);
}

#[test]
fn small_pinch_events_add_up_to_steps() {
    use zeus_app::model::zoom::{pinch_steps, ZoomGesture};
    let mut g = ZoomGesture::default();
    let total: i32 = (0..25).map(|_| g.feed(pinch_steps(0.01))).sum();
    assert_eq!(total, 2, "25 × 1 % = 25 % → 2 whole steps, the rest waits");
    assert_eq!(g.feed(pinch_steps(0.06)), 1);
}

#[test]
fn a_mouse_notch_is_one_step() {
    use zeus_app::model::zoom::{wheel_line_steps, ZoomGesture};
    let mut g = ZoomGesture::default();
    assert_eq!(g.feed(wheel_line_steps(3.)), 1);
    assert_eq!(g.feed(wheel_line_steps(-3.)), -1);
}

#[test]
fn changing_direction_drops_the_leftover() {
    use zeus_app::model::zoom::ZoomGesture;
    let mut g = ZoomGesture::default();
    assert_eq!(g.feed(0.9), 0);
    assert_eq!(g.feed(-0.5), 0);
    assert_eq!(g.feed(-0.5), -1);
}
