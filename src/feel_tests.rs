use super::*;

/// Numbers of any size and words of any kind come out as something the window can be drawn
/// with, and each is said; what isn't said stays as it was.
#[test]
fn whatever_is_read_is_within_bounds_and_said() {
    let wild = [json!(-1e308), json!(1e308), json!(-1), json!(0), json!(3.7), json!(255), json!(256), json!(u64::MAX), json!("x"), json!([]), json!({}), json!(true), json!(null)];
    let start = Feel { radius: 5, gap: 6, edge: Edge::Glow, width: 20, edges: [Some(Edge::Off); 5], solid: [Some(60); 5] };
    for v in &wild {
        for key in ["radius", "gap", "border", "border_width", "borders", "opacity"] {
            let doc = json!({ key: v });
            let mut notes = Vec::new();
            let got = Feel::read(doc.as_object().unwrap(), start, &mut notes);
            assert!(got.radius <= RADIUS_MOST && got.gap <= GAP_MOST && got.gap % 2 == 0 && WIDTH.contains(&got.width), "{key} {v}: {got:?}");
            let kept = Feel { radius: if key == "radius" { got.radius } else { 5 }, gap: if key == "gap" { got.gap } else { 6 }, width: if key == "border_width" { got.width } else { 20 }, ..start };
            assert_eq!(got, kept, "{key} {v} changed another part");
            if v.is_string() || v.is_array() || v.is_boolean() {
                assert_eq!(notes.len(), 1, "{key} {v}: {notes:?}");
            }
        }
        for part in Part::ALL {
            let doc = json!({ "borders": { part.key(): v }, "opacity": { part.key(): v } });
            let got = Feel::read(doc.as_object().unwrap(), start, &mut Vec::new());
            assert!(got.solid.iter().flatten().all(|s| SOLID.contains(s)), "{v}: {got:?}");
            assert_eq!(got.edges[part as usize].is_none() && got.solid[part as usize].is_none(), v.is_null(), "{v}");
        }
    }
    let mut notes = Vec::new();
    Feel::read(json!({ "radius": 999, "borders": { "nowhere": "crisp" } }).as_object().unwrap(), start, &mut notes);
    assert_eq!(notes, ["radius goes from 0 to 24: 24 is used", "borders has no part called \u{201c}nowhere\u{201d}"]);
}

#[test]
fn it_is_written_and_read_back_whole_and_the_usual_is_nothing_to_write() {
    assert_eq!(json!(Feel::default()), json!({}));
    let mut feel = Feel { radius: 0, gap: 20, edge: Edge::Off, width: 13, ..Default::default() };
    (feel.edges[2], feel.solid[4]) = (Some(Edge::Subtle), Some(25));
    assert_eq!(serde_json::from_value::<Feel>(json!(feel)).unwrap(), feel);
    let own = Own { radius: Some(7), edges: [None, Some(None), Some(Some(Edge::Glow)), None, None], solid: [Some(None), Some(Some(70)), None, None, None], ..Default::default() };
    assert_eq!(Own::read(&own.json()), own, "a part put back to the theme-wide edge is told from one never touched");
}

/// The presets are the three the settings say, and the one in the middle is as noobify comes.
#[test]
fn the_middle_choice_is_the_usual_one() {
    let usual = Feel::default();
    assert_eq!((CORNERS[1].1, DENSITY[1].1, EDGES[1].1, GROUNDS[0].1), (usual.radius, usual.gap, usual.edge, None));
    assert!(CORNERS.iter().all(|c| c.1 <= RADIUS_MOST) && DENSITY.iter().all(|d| d.1 <= GAP_MOST && d.1 % 2 == 0));
}

/// What lies over a theme: only what was set, but where that is the theme's own again.
#[test]
fn only_what_was_set_lies_over_another_theme() {
    let base = Feel { radius: 2, ..Default::default() };
    let mut own = Own::default();
    own.took(&base, &base, &Feel { gap: 4, ..base });
    assert_eq!((own.gap, own.radius), (Some(4), None));
    assert_eq!(own.over(&Feel { radius: 16, ..Default::default() }), Feel { radius: 16, gap: 4, ..Default::default() });
    own.took(&base, &Feel { gap: 4, ..base }, &base);
    assert!(own.is_none());
}

#[test]
fn a_corner_is_never_rounder_than_what_it_is_on() {
    for radius in [0, 7, RADIUS_MOST] {
        let _lent = lend(Feel { radius, ..Default::default() });
        for high in [4.0, 22.0, 400.0] {
            assert!(rounded(12.0, high) <= high / 2.0);
        }
    }
}
