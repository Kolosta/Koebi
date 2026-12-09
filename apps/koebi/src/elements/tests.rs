use koebi_geom::{Anchor, Subpath, Vector};

use super::*;

const OBJECT: NodeId = NodeId(3);

fn element(subpath: u32, anchor: u32, part: Part) -> Element {
    Element {
        object: OBJECT,
        subpath,
        anchor,
        part,
    }
}

/// A Bézier subpath of two symmetric anchors, 100 apart, handles 20 long, and a NURBS one
/// below; placed 10 to the right.
fn edited() -> Edited {
    let bezier = Subpath {
        anchors: vec![
            Anchor::symmetric(Point::new(0.0, 0.0), Vector::new(20.0, 0.0)),
            Anchor::symmetric(Point::new(100.0, 0.0), Vector::new(20.0, 0.0)),
        ],
        closed: false,
        spline: Spline::Bezier,
    };
    let nurbs = Subpath {
        anchors: vec![
            Anchor::symmetric(Point::new(0.0, 50.0), Vector::new(20.0, 0.0)),
            Anchor::corner(Point::new(50.0, 80.0)),
        ],
        closed: false,
        spline: Spline::Nurbs {
            order: 3,
            knots: koebi_geom::NurbsKnots::default(),
        },
    };
    edited_path(Path {
        subpaths: vec![bezier, nurbs],
    })
}

/// `path` edited, placed 10 to the right.
fn edited_path(path: Path) -> Edited {
    Edited {
        made: Some((0, 0, ElementMode::Point)),
        paths: vec![EditedPath {
            object: OBJECT,
            followers: path.followers(),
            path: Arc::new(path),
            world: Affine::translate(Vector::new(10.0, 0.0)),
        }],
        mode: ElementMode::Point,
        loose: Vec::new(),
    }
}

#[allow(clippy::cast_possible_truncation, reason = "test coordinates, small")]
fn screen(point: Point) -> Vec2 {
    Vec2::new(point.x as f32, point.y as f32)
}

fn world(point: Vec2) -> Point {
    Point::new(f64::from(point.x), f64::from(point.y))
}

/// A closed square 40 wide from the origin and an open line of two points 100 below; placed 10
/// to the right, picked and shown in `mode`.
fn shapes(mode: ElementMode) -> Edited {
    let corners = |points: &[(f64, f64)], closed| Subpath {
        anchors: points
            .iter()
            .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
            .collect(),
        closed,
        spline: Spline::Bezier,
    };
    let square = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)];
    let mut edited = edited_path(Path {
        subpaths: vec![
            corners(&square, true),
            corners(&[(0.0, 100.0), (40.0, 100.0)], false),
        ],
    });
    edited.mode = mode;
    edited
}

/// What lies at `pointer` within 5 pixels.
fn find(edited: &Edited, pointer: (f32, f32)) -> Option<Target> {
    let pointer = Vec2::new(pointer.0, pointer.1);
    edited.find(&Selection::default(), (&screen, &world), pointer, 5.0)
}

/// What a box from `min` to `max` holds, each element once.
fn boxed(edited: &Edited, min: (f32, f32), max: (f32, f32)) -> Vec<Element> {
    let rect = Rect::from_min_max(Vec2::new(min.0, min.1), Vec2::new(max.0, max.1));
    let mut out = Vec::new();
    edited.boxed(&Selection::default(), &screen, rect, &mut out);
    out.sort_unstable();
    out.dedup();
    out
}

fn points(at: &[(u32, u32)]) -> Vec<Element> {
    at.iter()
        .map(|&(subpath, anchor)| element(subpath, anchor, Part::Point))
        .collect()
}

#[test]
fn handles_show_on_touched_bezier_anchors_alone_and_are_picked_before_points() {
    let edited = edited();
    let mut selection = Selection::default();
    // Nothing touched: the first point's out handle, at (30, 0), is not shown.
    let near_handle = Vec2::new(27.0, 0.0);
    assert_eq!(edited.pick(&selection, &screen, near_handle, 9.0), None);
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(14.0, 3.0), 9.0),
        Some(element(0, 0, Part::Point))
    );
    // The point selected: its handles show, and the out handle wins over the point within
    // reach of both, though the point is nearer.
    selection.select_element(element(0, 0, Part::Point));
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(18.0, 0.0), 15.0),
        Some(element(0, 0, Part::Out))
    );
    assert_eq!(
        edited.pick(&selection, &screen, near_handle, 9.0),
        Some(element(0, 0, Part::Out))
    );
    // Beyond the reach, nothing.
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(60.0, 0.0), 9.0),
        None
    );
    // A NURBS anchor shows no handles, touched or not.
    selection.select_element(element(1, 0, Part::Point));
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(29.0, 50.0), 9.0),
        None
    );
}

#[test]
fn a_junction_shows_its_leads_point_and_every_members_handles() {
    // A branch from the second point of the Bézier subpath, its start leaving with a
    // handle up.
    let mut path = Arc::unwrap_or_clone(edited().paths.swap_remove(0).path);
    let junction = Some(path.new_junction());
    path.subpaths[0].anchors[1].junction = junction;
    path.subpaths.push(Subpath {
        anchors: vec![
            Anchor {
                handle_out: Some(Vector::new(0.0, -20.0)),
                junction,
                ..Anchor::corner(Point::new(100.0, 0.0))
            },
            Anchor::corner(Point::new(100.0, -50.0)),
        ],
        closed: false,
        spline: Spline::Bezier,
    });
    let edited = edited_path(path);
    let mut selection = Selection::default();
    // One point at the junction, the lead's.
    let rect = Rect::from_min_max(Vec2::new(105.0, -5.0), Vec2::new(115.0, 5.0));
    let mut out = Vec::new();
    edited.boxed(&selection, &screen, rect, &mut out);
    assert_eq!(out, [element(0, 1, Part::Point)]);
    // The lead selected: the branch start's handle shows too.
    selection.select_element(element(0, 1, Part::Point));
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(110.0, -18.0), 9.0),
        Some(element(2, 0, Part::Out))
    );
}

#[test]
fn hidden_points_show_nothing_and_are_not_picked() {
    let mut path = Arc::unwrap_or_clone(edited().paths.swap_remove(0).path);
    path.subpaths[0].anchors[1].hidden = true;
    let edited = edited_path(path);
    let mut selection = Selection::default();
    selection.select_element(element(0, 1, Part::Out));
    let rect = Rect::from_min_max(Vec2::new(-20.0, -5.0), Vec2::new(200.0, 5.0));
    let mut out = Vec::new();
    edited.boxed(&selection, &screen, rect, &mut out);
    assert_eq!(out, [element(0, 0, Part::Point)]);
    assert_eq!(
        edited.pick(&selection, &screen, Vec2::new(110.0, 0.0), 9.0),
        None
    );
}

#[test]
fn a_box_holds_the_points_and_the_handles_shown_inside_it() {
    let edited = edited();
    let mut selection = Selection::default();
    let rect = Rect::from_min_max(Vec2::new(-20.0, -5.0), Vec2::new(115.0, 5.0));
    let mut out = Vec::new();
    edited.boxed(&selection, &screen, rect, &mut out);
    assert_eq!(
        out,
        [element(0, 0, Part::Point), element(0, 1, Part::Point)]
    );
    // The second anchor touched: its in handle, at (90, 0), is inside; its out handle, at
    // (130, 0), is not.
    selection.select_element(element(0, 1, Part::Out));
    out.clear();
    edited.boxed(&selection, &screen, rect, &mut out);
    assert_eq!(
        out,
        [
            element(0, 0, Part::Point),
            element(0, 1, Part::Point),
            element(0, 1, Part::In)
        ]
    );
}

#[test]
fn the_paths_are_gathered_again_only_when_the_document_changes() {
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![Subpath {
            anchors: vec![
                Anchor::corner(Point::ORIGIN),
                Anchor::corner(Point::new(5.0, 0.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let object = ops::add_shape(&mut document, page.stack, ops::Shape::Path(path)).unwrap();
    let mut session = Session::new(document);
    let mut edited = Edited::default();
    // Outside Edit mode, nothing.
    edited.refresh(&session, 1);
    assert_eq!(edited.paths, []);
    let mut selection = Selection::default();
    selection.select(object);
    session
        .select(koebi_doc::session::Owner(1), selection)
        .unwrap();
    session.set_mode(Mode::Edit).unwrap();
    edited.refresh(&session, 1);
    assert_eq!(edited.paths.len(), 1);
    assert_eq!(edited.paths[0].object, object);
    // Kept as it is while nothing changes; gathered again for another document.
    let kept = edited.clone();
    edited.paths[0].world = Affine::translate(Vector::new(1.0, 0.0));
    edited.refresh(&session, 1);
    assert_ne!(edited, kept);
    edited.refresh(&session, 2);
    assert_eq!(edited.paths, kept.paths);
    // Back in Object mode, none.
    session.set_mode(Mode::Object).unwrap();
    edited.refresh(&session, 2);
    assert_eq!(edited.paths, []);
}

#[test]
fn segment_mode_picks_the_nearest_segment_and_selects_its_two_points() {
    let edited = shapes(ElementMode::Segment);
    let segment =
        |subpath, from, to| Some(Target::Segment(OBJECT, SegmentAt { subpath, from, to }));
    // The top side, the side closing the square, the open line; nothing amid the square.
    assert_eq!(find(&edited, (30.0, 3.0)), segment(0, 0, 1));
    assert_eq!(find(&edited, (12.0, 20.0)), segment(0, 3, 0));
    assert_eq!(find(&edited, (30.0, 98.0)), segment(1, 0, 1));
    assert_eq!(find(&edited, (30.0, 20.0)), None);
    let closing = find(&edited, (12.0, 20.0)).unwrap();
    assert_eq!(edited.parts(closing), points(&[(0, 0), (0, 3)]));
    // A box holds the segments wholly inside it, not those it cuts.
    assert_eq!(
        boxed(&edited, (5.0, -5.0), (55.0, 20.0)),
        points(&[(0, 0), (0, 1)])
    );
    assert_eq!(
        boxed(&edited, (5.0, -5.0), (30.0, 50.0)),
        points(&[(0, 0), (0, 3)])
    );
    assert_eq!(boxed(&edited, (5.0, -5.0), (30.0, 30.0)), []);
}

#[test]
fn face_mode_picks_a_face_by_its_dot_or_inside_and_selects_all_its_points() {
    let edited = shapes(ElementMode::Face);
    let face = Target::Face(OBJECT, 0);
    let square = Some(face);
    // The dot at the square's center, inside away from it; the open line is no face.
    assert_eq!(find(&edited, (32.0, 22.0)), square);
    assert_eq!(find(&edited, (14.0, 36.0)), square);
    assert_eq!(find(&edited, (30.0, 100.0)), None);
    assert_eq!(find(&edited, (70.0, 20.0)), None);
    assert_eq!(
        edited.parts(face),
        points(&[(0, 0), (0, 1), (0, 2), (0, 3)])
    );
    // A box holds the faces whose dot it holds.
    assert_eq!(
        boxed(&edited, (25.0, 15.0), (35.0, 25.0)),
        points(&[(0, 0), (0, 1), (0, 2), (0, 3)])
    );
    assert_eq!(boxed(&edited, (5.0, -5.0), (25.0, 50.0)), []);
}

#[test]
fn point_mode_picks_points_and_handles_as_before() {
    let edited = shapes(ElementMode::Point);
    assert_eq!(
        find(&edited, (49.0, 1.0)),
        Some(Target::Part(element(0, 1, Part::Point)))
    );
    assert_eq!(find(&edited, (30.0, 3.0)), None);
    assert_eq!(
        boxed(&edited, (5.0, -5.0), (30.0, 50.0)),
        points(&[(0, 0), (0, 3)])
    );
}

#[test]
fn a_segment_from_a_junction_member_stands_for_its_lead_and_shows_selected() {
    // The branch of the junction fixture: from the Bézier subpath's second point, upward.
    let mut path = Arc::unwrap_or_clone(edited().paths.swap_remove(0).path);
    let junction = Some(path.new_junction());
    path.subpaths[0].anchors[1].junction = junction;
    path.subpaths.push(Subpath {
        anchors: vec![
            Anchor {
                junction,
                ..Anchor::corner(Point::new(100.0, 0.0))
            },
            Anchor::corner(Point::new(100.0, -50.0)),
        ],
        closed: false,
        spline: Spline::Bezier,
    });
    let mut edited = edited_path(path);
    edited.mode = ElementMode::Segment;
    let branch = SegmentAt {
        subpath: 2,
        from: 0,
        to: 1,
    };
    assert_eq!(
        find(&edited, (111.0, -25.0)),
        Some(Target::Segment(OBJECT, branch))
    );
    let parts = edited.parts(Target::Segment(OBJECT, branch));
    assert_eq!(parts, points(&[(0, 1), (2, 1)]));
    assert!(edited.paths[0].segment_selected(&parts, branch));
}

#[test]
fn deselecting_a_segment_or_a_face_keeps_the_points_another_selected_one_holds() {
    let edited = shapes(ElementMode::Segment);
    let mut selection = Selection::default();
    for element in points(&[(0, 0), (0, 1), (0, 2)]) {
        selection.select_element(element);
    }
    let segment = |from, to| {
        Target::Segment(
            OBJECT,
            SegmentAt {
                subpath: 0,
                from,
                to,
            },
        )
    };
    // The corner between the two selected sides stays for the other one.
    assert_eq!(
        edited.released(&selection, segment(0, 1)),
        points(&[(0, 0)])
    );
    assert_eq!(
        edited.released(&selection, segment(1, 2)),
        points(&[(0, 2)])
    );
    // A triangle sharing the square's second corner through a junction: deselecting the
    // square keeps that corner for the triangle.
    let mut path = Arc::unwrap_or_clone(edited.paths[0].path.clone());
    let junction = Some(path.new_junction());
    path.subpaths[0].anchors[1].junction = junction;
    path.subpaths.push(Subpath {
        anchors: vec![
            Anchor {
                junction,
                ..Anchor::corner(Point::new(40.0, 0.0))
            },
            Anchor::corner(Point::new(80.0, 0.0)),
            Anchor::corner(Point::new(60.0, -30.0)),
        ],
        closed: true,
        spline: Spline::Bezier,
    });
    let mut edited = edited_path(path);
    edited.mode = ElementMode::Face;
    for element in points(&[(0, 3), (2, 1), (2, 2)]) {
        selection.select_element(element);
    }
    assert_eq!(
        edited.released(&selection, Target::Face(OBJECT, 0)),
        points(&[(0, 0), (0, 2), (0, 3)])
    );
    assert_eq!(
        edited.released(&selection, Target::Face(OBJECT, 2)),
        points(&[(2, 1), (2, 2)])
    );
}

#[test]
fn what_no_selected_segment_or_face_holds_is_loose() {
    let edited = shapes(ElementMode::Segment);
    let mut selected = points(&[(0, 0), (0, 1), (1, 0)]);
    selected.push(element(0, 2, Part::Out));
    selected.sort_unstable();
    let loose = |mode| {
        let mut out = Vec::new();
        edited.paths[0].loose(&selected, mode, &mut out);
        out
    };
    // The top side holds its two points; the handle and the line's lone point are loose.
    assert_eq!(
        loose(ElementMode::Segment),
        [element(0, 2, Part::Out), element(1, 0, Part::Point)]
    );
    // No face is whole: everything is loose; Point mode shows everything itself.
    assert_eq!(loose(ElementMode::Face), selected);
    assert_eq!(loose(ElementMode::Point), []);
}

#[test]
fn a_flattened_path_picks_faces_by_their_dot_alone() {
    let mut edited = shapes(ElementMode::Face);
    // No inverse: the pointer cannot be inside, but the dot, at (0, 20), still picks.
    edited.paths[0].world = Affine::scale(0.0, 1.0);
    assert_eq!(find(&edited, (14.0, 36.0)), None);
    assert_eq!(find(&edited, (1.0, 21.0)), Some(Target::Face(OBJECT, 0)));
}
