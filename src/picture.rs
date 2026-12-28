//! Draws maps without a window and saves them, to look at a change:
//! `cargo test --release -- --ignored`. The pictures are target/picture-*.png.

use crate::map::{Map, Painter};
use crate::options::Options;
use std::time::Instant;

fn save(painter: &Painter, name: &str) {
    let path = format!("{}/target/picture-{name}.png", env!("CARGO_MANIFEST_DIR"));
    painter.frame.save_png(path).unwrap();
}

#[test]
#[ignore = "is for looking at"]
fn the_long_night_draws_pictures() {
    let options = Options::default();
    let mut map = Map::new(options.rules(), 16.0 / 9.0, 3, 3);
    let mut painter = Painter::new(&map, 1080).unwrap();
    map.summon_night();
    let run = |map: &mut Map, seconds: f32| {
        for _ in 0..(seconds * 30.0) as usize {
            map.step(1.0 / 30.0);
        }
    };
    while map.night().is_none() {
        run(&mut map, 0.5);
    }
    run(&mut map, 17.0);
    painter.paint(&map);
    save(&painter, "night-falling");
    run(&mut map, 25.0);
    painter.paint(&map);
    save(&painter, "night-deep");
    let started = Instant::now();
    for _ in 0..90 {
        map.step(1.0 / 30.0);
        painter.paint(&map);
    }
    println!("night: {:?} a frame", started.elapsed() / 90);
}

#[test]
#[ignore = "is for looking at"]
fn maps_draw_pictures() {
    let options = Options::default();
    for seed in [3, 8, 21] {
        let started = Instant::now();
        let mut map = Map::new(options.rules(), 16.0 / 9.0, seed, seed as usize % 4);
        let mut painter = Painter::new(&map, 1080).unwrap();
        println!("seed {seed}: made in {:?}", started.elapsed());

        // A few seconds in, with the first event under way.
        let mut event = false;
        for _ in 0..4000 {
            map.step(1.0 / 30.0);
            if map.focus.as_ref().is_some_and(|e| e.along() > 0.5) {
                event = true;
                break;
            }
        }
        let started = Instant::now();
        painter.paint(&map);
        println!("seed {seed}: first frame {:?}", started.elapsed());
        assert!(event, "no event in seed {seed}");
        save(&painter, &format!("{seed}-event"));

        // Much later.
        for _ in 0..16_000 {
            map.step(1.0 / 30.0);
            if map.over() {
                break;
            }
        }
        painter.paint(&map);
        save(&painter, &format!("{seed}-later"));

        let started = Instant::now();
        let mut slowest = std::time::Duration::ZERO;
        for _ in 0..90 {
            let frame = Instant::now();
            map.step(1.0 / 30.0);
            painter.paint(&map);
            slowest = slowest.max(frame.elapsed());
        }
        println!(
            "seed {seed}: {:?} a frame, slowest {slowest:?}",
            started.elapsed() / 90
        );
    }
}
