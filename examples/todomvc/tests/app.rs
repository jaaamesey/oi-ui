//! TodoMVC, used the way a person would, without a window.
#![cfg(feature = "headless")]
use oi_ui::{
    element::Role,
    headless::Harness,
    reactive::{warnings, watch_repeats},
    semantics::semantics,
    storage,
    window::Window,
};

fn open(w: f32, saved: &str) -> Harness {
    storage::save("todos", saved);
    Harness::new(
        Window {
            w,
            h: 175.0,
            ..Default::default()
        },
        |window| oi_ui::element::component(todomvc::App::props().window(oi_ui::reactive::Mut(window))),
    )
}
fn rows(h: &Harness) -> Vec<String> {
    semantics(&h.stage)
        .into_iter()
        .filter(|n| n.role == Role::Checkbox)
        .map(|n| n.label.to_string())
        .collect()
}
fn says(h: &Harness, text: &str) -> bool {
    semantics(&h.stage).iter().any(|n| *n.label == *text)
}

#[test]
fn adding_trims_and_ignores_blanks() {
    let mut h = open(200.0, "");
    assert!(!says(&h, "All"), "an empty list shows no footer");
    for t in ["  Buy milk ", "   ", "Ring Åsa"] {
        h.text(t);
        h.key("Enter");
        if t.trim().is_empty() {
            h.key("Ctrl+a");
            h.key("Backspace")
        }
    }
    assert_eq!(rows(&h), ["Buy milk", "Ring Åsa"]);
    assert!(says(&h, "2 items left"));
    assert_eq!(storage::load("todos").as_deref(), Some("-Buy milk\n-Ring Åsa"));
}

#[test]
fn toggling_filtering_and_clearing() {
    let mut h = open(200.0, "-a\nxb\n-c");
    h.click("Button:Completed");
    assert_eq!(
        (rows(&h), &*h.stage.window.peek().route),
        (vec!["b".into()], "/completed")
    );
    h.click("Checkbox:b");
    assert!(rows(&h).is_empty() && says(&h, "Nothing completed yet"));
    h.click("Button:All");
    h.click("Mark all as complete");
    assert!(says(&h, "0 items left"));
    h.click("Mark all as complete");
    assert!(says(&h, "3 items left"));
    h.click("Checkbox:a");
    assert!(says(&h, "2 items left"));
    h.click("Clear completed");
    assert_eq!(rows(&h), ["b", "c"]);
    h.click("Delete b");
    assert!(says(&h, "1 item left"));
}

#[test]
fn editing_commits_cancels_and_deletes() {
    let mut h = open(200.0, "-a\n-b");
    let edit = |h: &mut Harness, row: &str, to: &str, end: &str| {
        h.double_click(&format!("Text:{row}"));
        h.key("Ctrl+a");
        if to.is_empty() {
            h.key("Backspace")
        } else {
            h.text(to)
        }
        h.key(end)
    };
    edit(&mut h, "a", "  apple ", "Enter");
    edit(&mut h, "b", "banana", "Escape");
    assert_eq!(rows(&h), ["apple", "b"]);
    h.double_click("Text:b");
    h.text("lueberry");
    h.click("What needs to be done?");
    assert_eq!(rows(&h), ["apple", "blueberry"], "leaving the field keeps the edit");
    edit(&mut h, "apple", "", "Enter");
    assert_eq!(rows(&h), ["blueberry"]);
}

#[test]
fn a_row_scrolled_away_keeps_its_place_and_state() {
    let mut h = open(200.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    h.click("Checkbox:1");
    h.swipe(100.0, 150.0, 0.0, -100.0);
    h.wait(3000.0);
    assert!(h.get("Checkbox:1").rect.y < 0.0);
    assert_eq!(h.get("Checkbox:1").checked, Some(true));
}

/// A finger landing on a moving list holds it exactly there, however unsteady the finger, and presses nothing.
#[test]
fn a_finger_stops_a_moving_list_dead() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    // Once in the middle, and once while bouncing off the top edge.
    for (by, ms) in [(-100.0, 200.0), (125.0, 60.0)] {
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: -1e6,
        });
        h.swipe(50.0, 75.0, 0.0, by);
        h.wait(ms);
        let at = top(&h);
        h.send(Down {
            id: 1,
            x: 10.0,
            y: 75.0,
            touch: true,
            shift: false,
        });
        assert_eq!(top(&h), at, "landing moved it");
        for (dy, ms) in [(0.75, 1.0), (1.5, 1.0), (1.0, 120.0)] {
            h.now += ms;
            h.send(Move {
                id: 1,
                x: 10.0,
                y: 75.0 + dy,
                touch: true,
            })
        }
        h.wait(200.0);
        assert_eq!(top(&h), at, "it crept while held");
        if by < 0.0 {
            h.send(Up {
                id: 1,
                x: 10.0,
                y: 76.0,
                touch: true,
            });
            h.wait(500.0);
            assert_eq!(top(&h), at, "letting go moved it");
            assert!(h.get("300 left").rect.y > 0.0, "the tap ticked something");
        } else {
            assert!(at > 12.0, "it wasn't past the edge: {at}");
            h.send(Up {
                id: 1,
                x: 10.0,
                y: 76.0,
                touch: true,
            });
            h.wait(2000.0);
            assert_eq!(top(&h), 12.0, "it should settle at the edge");
        }
    }
    // One uneven event mustn't throw the list.
    let at = top(&h);
    h.send(Down {
        id: 1,
        x: 10.0,
        y: 75.0,
        touch: true,
        shift: false,
    });
    h.now += 1.0;
    h.send(Move {
        id: 1,
        x: 10.0,
        y: 72.5,
        touch: true,
    });
    h.send(Up {
        id: 1,
        x: 10.0,
        y: 72.5,
        touch: true,
    });
    h.wait(1000.0);
    assert!((top(&h) - at).abs() <= 10.0, "thrown from {at} to {}", top(&h));
}

/// The scroll bar can be dragged while it shows: straight away with a mouse, after a moment's rest with a finger.
#[test]
fn the_scroll_bar_can_be_dragged() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    let height = h.stage.window.peek().h;
    for (touch, rest) in [(false, 0.0), (true, 200.0)] {
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: 10.0,
        });
        let at = top(&h);
        h.send(Down {
            id: 1,
            x: 98.5,
            y: 3.0,
            touch,
            shift: false,
        });
        h.wait(rest);
        assert_eq!(top(&h), at);
        h.send(Move {
            id: 1,
            x: 75.0,
            y: 3.0 + height / 2.0,
            touch,
        });
        assert!(
            top(&h) < -1250.0,
            "halfway down the bar is halfway down the list, not {}",
            top(&h)
        );
        h.wait(2000.0);
        h.send(Move {
            id: 1,
            x: 75.0,
            y: 1250.0,
            touch,
        });
        assert!(
            h.get("300 left").rect.y < height,
            "the end of the bar is the end of the list"
        );
        h.send(Up {
            id: 1,
            x: 75.0,
            y: 1250.0,
            touch,
        });
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: -1e6,
        });
    }
    // Letting go of the bar mid-flick keeps the list going for a while. With a mouse it stays put.
    for (touch, rest) in [(true, 200.0), (false, 0.0)] {
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: 10.0,
        });
        h.send(Down {
            id: 1,
            x: 98.5,
            y: 3.0,
            touch,
            shift: false,
        });
        h.wait(rest);
        let from = top(&h);
        for i in 1..=6 {
            h.wait(16.0);
            h.send(Move {
                id: 1,
                x: 98.5,
                y: 3.0 + i as f32 * 2.5,
                touch,
            })
        }
        h.send(Up {
            id: 1,
            x: 98.5,
            y: 18.0,
            touch,
        });
        let at = top(&h);
        h.wait(1500.0);
        // A finger at that speed (2.5 units every 16ms) gets a glide of 78 anywhere: speed / -ln(0.998). Here the list went further than the finger
        // did, and goes on like that, up to 8 times as fast.
        if touch {
            let glide = 78.0 * ((from - at) / 15.0).min(8.0);
            let went = at - top(&h);
            assert!(
                glide > 4.0 * 78.0 && (went - glide).abs() < glide * 0.08,
                "{went} rather than {glide}"
            )
        } else {
            assert_eq!(top(&h), at)
        }
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: -1e6,
        });
    }
    // A finger that moves straight away scrolls the usual way.
    h.send(Wheel {
        x: 50.0,
        y: 75.0,
        dx: 0.0,
        dy: 10.0,
    });
    let at = top(&h);
    h.swipe(98.5, 15.0, 0.0, -12.5);
    assert!(top(&h) < at && top(&h) > at - 50.0);
}

/// Pulled past the edge and flicked back in one motion, a list goes on the way it was flicked, from either end.
#[test]
fn a_flick_back_from_past_the_edge_keeps_going() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    for (way, pulls, flicks) in [(1.0, 12, 4), (1.0, 3, 3), (1.0, 12, 2), (-1.0, 12, 4), (-1.0, 3, 3)] {
        h.send(Wheel {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: -1e6 * way,
        });
        h.wait(1000.0);
        let rest = top(&h);
        let mut y = 75.0;
        h.send(Down {
            id: 1,
            x: 25.0,
            y,
            touch: true,
            shift: false,
        });
        for i in 0..pulls + flicks {
            y += if i < pulls { 3.75 * way } else { -5.0 * way };
            h.wait(16.0);
            h.send(Move {
                id: 1,
                x: 25.0,
                y,
                touch: true,
            })
        }
        h.send(Up {
            id: 1,
            x: 25.0,
            y,
            touch: true,
        });
        h.wait(3000.0);
        let gone = (rest - top(&h)) * way;
        assert!(gone > 62.5, "way {way}, pulled {pulls}, flicked {flicks}: went {gone}");
    }
    // The finger rolling back a little as it lifts doesn't turn the flick round, or stop it.
    h.send(Wheel {
        x: 50.0,
        y: 75.0,
        dx: 0.0,
        dy: -1e6,
    });
    let rest = top(&h);
    h.send(Down {
        id: 1,
        x: 25.0,
        y: 75.0,
        touch: true,
        shift: false,
    });
    for y in [70.0, 65.0, 60.0, 55.0, 55.5] {
        h.wait(16.0);
        h.send(Move {
            id: 1,
            x: 25.0,
            y,
            touch: true,
        })
    }
    h.send(Up {
        id: 1,
        x: 25.0,
        y: 55.5,
        touch: true,
    });
    h.wait(3000.0);
    assert!(rest - top(&h) > 100.0, "went {}", rest - top(&h));
}

/// A finger can pull the scroll bar a little past its ends, or throw it there, and it comes back. A mouse can't.
#[test]
fn the_scroll_bar_gives_a_little_at_the_ends() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..60).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &oi_ui::headless::Harness| h.get("todos").rect.y;
    let start = top(&h);
    for touch in [true, false] {
        let grab = |h: &mut oi_ui::headless::Harness| {
            // It shows once there's been some scrolling.
            for dy in [10.0, -1e6] {
                h.send(Wheel {
                    x: 50.0,
                    y: 75.0,
                    dx: 0.0,
                    dy,
                })
            }
            h.send(Down {
                id: 1,
                x: 98.5,
                y: 3.0,
                touch,
                shift: false,
            });
            h.wait(200.0);
        };
        grab(&mut h);
        for y in [-5.0, -15.0, -25.0] {
            h.wait(16.0);
            h.send(Move {
                id: 1,
                x: 98.5,
                y,
                touch,
            })
        }
        let past = top(&h) - start;
        if touch {
            assert!(past > 2.0 && past < 10.0, "pulled {past} past the top")
        } else {
            assert_eq!(past, 0.0)
        }
        h.send(Up {
            id: 1,
            x: 98.5,
            y: -25.0,
            touch,
        });
        let mut most = 0.0f32;
        for _ in 0..80 {
            h.wait(16.0);
            most = most.max(top(&h) - start)
        }
        assert!(most < 20.0, "came {most} past the top");
        assert_eq!(top(&h), start, "and comes back");

        // Thrown at the bottom.
        grab(&mut h);
        h.send(Move {
            id: 1,
            x: 98.5,
            y: 1250.0,
            touch,
        });
        h.wait(300.0);
        h.send(Up {
            id: 1,
            x: 98.5,
            y: 1250.0,
            touch,
        });
        h.wait(1500.0);
        let end = top(&h);
        grab(&mut h);
        let bottom = h.stage.window.peek().h;
        for i in 1..=8 {
            h.wait(16.0);
            h.send(Move {
                id: 1,
                x: 98.5,
                y: 3.0 + bottom * i as f32 / 8.0,
                touch,
            })
        }
        h.send(Up {
            id: 1,
            x: 98.5,
            y: 3.0 + bottom,
            touch,
        });
        let mut most = end - top(&h);
        for _ in 0..120 {
            h.wait(16.0);
            most = most.max(end - top(&h))
        }
        if touch {
            assert!(most > 8.0 && most < 90.0, "thrown {most} past the end")
        } else {
            assert!(most <= 0.0, "{most}")
        }
        assert_eq!(top(&h), end, "and comes back");
    }
}

/// The promise the layout rests on, held to a whole app: whatever happens, no value is worked out twice for one frame.
#[test]
fn nothing_is_solved_twice_in_a_frame() {
    let mut h = open(
        900.0,
        &(0..40)
            .map(|i| {
                format!(
                    "{}todo {i} with enough words to wrap when the window gets narrow",
                    if i % 2 == 0 { 'x' } else { '-' }
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    );
    watch_repeats();
    for w in [225.0, 160.0, 130.0, 117.5, 95.0, 80.0, 175.0] {
        h.resize(w, 175.0);
        assert!(watch_repeats().0 <= 1, "at {w}")
    }
    h.click("Mark all as complete");
    watch_repeats();
    for _ in 0..20 {
        h.wait(16.0);
        let r = watch_repeats();
        assert!(r.0 <= 1, "{r:?}")
    }
    assert!(warnings().is_empty(), "{:?}", warnings());
}

#[test]
fn a_double_tap_edits_and_a_keyboard_opening_does_not_cover_it() {
    let mut h = open(
        97.5,
        &(0..9).map(|i| format!("-todo {i}")).collect::<Vec<_>>().join("\n"),
    );
    h.stage.window.update(|w| w.touch = true);
    for _ in 0..2 {
        h.tap("Text:todo 8");
    }
    let edit = h.get("Edit todo");
    assert!(edit.focused);
    h.resize(97.5, 100.0);
    let r = h.get("Edit todo").rect;
    // It scrolls by whole pixels, so to the nearest one.
    assert!(r.y >= 0.0 && r.bottom() <= 100.125, "{r:?}");
    h.text("!");
    h.key("Enter");
    assert!(rows(&h).contains(&"todo 8!".to_string()));
}

#[test]
#[should_panic(expected = "could be any of these")]
fn a_name_shared_by_several_things_is_refused() {
    open(200.0, "-a").click("a")
}

/// Two todos may say the same. Removing one leaves the other, and rows that stay keep what was going on in them.
#[test]
fn todos_that_look_alike_are_told_apart() {
    let mut h = open(200.0, "-a\n-b\n-a");
    let r = semantics(&h.stage)
        .into_iter()
        .rfind(|n| *n.label == *"Delete a")
        .unwrap()
        .rect;
    h.click_at(r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert_eq!(rows(&h), ["a", "b"]);
    h.double_click("Text:b");
    h.key("Ctrl+a");
    h.text("being edited");
    h.send(oi_ui::stage::Event::Activate(h.get("Delete a").id));
    assert_eq!(
        semantics(&h.stage)
            .iter()
            .find(|n| *n.label == *"Edit todo")
            .and_then(|n| n.value.as_deref()),
        Some("being edited")
    );
}

/// A trackpad is a finger: the same movement puts the list in the same places, all the way through.
#[test]
fn a_trackpad_moves_the_list_as_a_finger_does() {
    use oi_ui::{headless::Harness, stage::Event::*};
    let list = (0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n");
    let (x, y) = (50.0, 75.0);
    // Where the list starts, how far each 16ms takes it, how long the fingers rest, and how far it has to stretch.
    let run = |pad: bool, from: f32, moves: &[f32], rest: usize| {
        let mut h = open(100.0, &list);
        let top = |h: &Harness| h.get("todos").rect.y;
        let home = top(&h);
        h.send(Wheel {
            x,
            y,
            dx: 0.0,
            dy: from,
        });
        let (mut at, mut path) = (y, vec![]);
        if !pad {
            h.send(Down {
                id: 1,
                x,
                y,
                touch: true,
                shift: false,
            })
        }
        for by in moves {
            h.wait(16.0);
            at += by;
            h.send(if pad {
                Pad { x, y, dx: 0.0, dy: -by }
            } else {
                Move {
                    id: 1,
                    x,
                    y: at,
                    touch: true,
                }
            });
            path.push(top(&h) - home);
        }
        for _ in 0..rest {
            h.wait(16.0);
            path.push(top(&h) - home)
        }
        h.send(if pad {
            PadUp
        } else {
            Up {
                id: 1,
                x,
                y: at,
                touch: true,
            }
        });
        for _ in 0..90 {
            h.wait(16.0);
            path.push(top(&h) - home)
        }
        path
    };
    for (what, from, moves, rest, stretch) in [
        ("pull and hold", 0.0, vec![5.0; 10], 125, 20.0),
        ("pull and release", 0.0, vec![5.0; 10], 0, 20.0),
        ("flick into the edge", 100.0, vec![7.5; 8], 0, 5.0),
    ] {
        let (finger, pad) = (run(false, from, &moves, rest), run(true, from, &moves, rest));
        assert_eq!(finger, pad, "{what}");
        let most = pad.iter().copied().fold(0.0, f32::max);
        assert!(most > stretch, "{what}: {most}");
        assert_eq!(pad.last(), Some(&0.0), "{what}: it's back");
        if rest > 0 {
            let held = &pad[moves.len() - 1..moves.len() + rest];
            assert!(held.iter().all(|p| *p == held[0]), "{what}: {held:?}")
        }
    }
}

/// Turning round while stretched scrolls again, letting go glides, and a mouse wheel stops at the edges.
#[test]
fn a_trackpad_turns_round_and_glides() {
    use oi_ui::{headless::Harness, stage::Event::*};
    let mut h = open(100.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &Harness| h.get("todos").rect.y;
    let rest = top(&h);
    let (x, y) = (50.0, 75.0);
    let push = |h: &mut Harness, dy: f32| {
        h.wait(16.0);
        h.send(Pad { x, y, dx: 0.0, dy })
    };
    for _ in 0..5 {
        h.wait(16.0);
        h.send(Wheel {
            x,
            y,
            dx: 0.0,
            dy: -5.0,
        })
    }
    assert_eq!(top(&h), rest);
    for _ in 0..4 {
        push(&mut h, -5.0)
    }
    assert!(top(&h) > rest);
    for _ in 0..12 {
        push(&mut h, 5.0)
    }
    assert!(top(&h) < rest - 15.0);
    h.send(PadUp);
    let left = top(&h);
    h.wait(100.0);
    assert!(top(&h) < left - 15.0, "it glides on");
}

/// Events that were held up come all at once, which looks like a flick no hand could do.
#[test]
fn late_events_do_not_throw_the_list_off_screen() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..30).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let home = h.get("todos").rect.y;
    for _ in 0..9 {
        h.wait(1.0);
        h.send(Pad {
            x: 50.0,
            y: 75.0,
            dx: 0.0,
            dy: -25.0,
        })
    }
    h.send(PadUp);
    let mut most = 0.0f32;
    for _ in 0..120 {
        h.wait(16.0);
        most = most.max(h.get("todos").rect.y - home)
    }
    assert!(most < 175.0, "still in the window: {most}");
    assert_eq!(h.get("todos").rect.y, home);
}

/// Scroll bars are there whenever a mouse or trackpad is, and only while scrolling when it's fingers.
#[test]
fn scroll_bars_stay_for_pointers() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..100).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let bar = |h: &mut oi_ui::headless::Harness| {
        h.wait(1500.0);
        let (w, _, p) = h.pixels();
        (0..200).any(|y| {
            let i = ((y * w + w - 6) * 4) as usize;
            p[i].abs_diff(p[((y * w + w - 14) * 4) as usize]) > 30
        })
    };
    assert!(bar(&mut h));
    h.send(Down {
        id: 1,
        x: 1.25,
        y: 75.0,
        touch: true,
        shift: false,
    });
    h.send(Up {
        id: 1,
        x: 1.25,
        y: 75.0,
        touch: true,
    });
    assert!(!bar(&mut h));
    h.send(Move {
        id: 0,
        x: 1.25,
        y: 75.0,
        touch: false,
    });
    assert!(bar(&mut h));
}

#[test]
fn a_flick_doesnt_stumble_as_the_finger_lifts() {
    use oi_ui::stage::Event::*;
    let mut h = open(100.0, &(0..300).map(|i| format!("-{i}")).collect::<Vec<_>>().join("\n"));
    let top = |h: &Harness| h.get("todos").rect.y;
    h.send(Down {
        id: 1,
        x: 50.0,
        y: 150.0,
        touch: true,
        shift: false,
    });
    // At 120 frames a second, lifting most of a frame after the last move.
    for i in 1..=12 {
        h.wait(8.0);
        h.send(Move {
            id: 1,
            x: 50.0,
            y: 150.0 - 8.0 * i as f32,
            touch: true,
        })
    }
    h.wait(1.0);
    let before = top(&h);
    h.now += 7.0;
    h.send(Up {
        id: 1,
        x: 50.0,
        y: 54.0,
        touch: true,
    });
    h.now += 1.0;
    h.stage.draw(h.now);
    let moved = before - top(&h);
    assert!((6.0..10.0).contains(&moved), "it was going 8 a frame, then {moved}");
}

/// Whatever else is on screen, drawing it again would cost far more than the caret or the letter that changed.
#[test]
fn a_caret_and_a_letter_redraw_only_themselves() {
    let mut h = open(200.0, "-Milk\n+Bread");
    let area = |h: &Harness| h.last.as_ref().unwrap().damage.iter().map(|d| d.area()).sum::<f32>();
    for text in ["", "E", "g"] {
        if !text.is_empty() {
            h.text(text)
        }
        let field = h.stage.focused().map(|f| h.stage.locate(f)).unwrap();
        if !text.is_empty() {
            assert!(
                area(&h) <= field.area(),
                "{:?} for a letter",
                h.last.as_ref().unwrap().damage
            )
        }
        h.wait(400.0);
        for _ in 0..4 {
            h.wait(530.0);
            assert!(
                area(&h) < 6.25,
                "{:?} for a caret after {text:?}",
                h.last.as_ref().unwrap().damage
            )
        }
    }
}
