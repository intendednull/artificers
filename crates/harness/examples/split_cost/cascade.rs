//! `split_cost cascade`: the most expensive spells, whose pieces release or split again.
//!
//! ```sh
//! split_cost cascade                     # counts and times the worst ones in every scene
//! split_cost cascade counts              # the same without times, for a busy machine
//! split_cost cascade one "RECIPE" SCENE [again]   # one spell: practice, duel, live2 or live6
//! split_cost cascade search              # looks for the worst that split again: a few minutes on 4 cores
//! split_cost cascade fire                # the same among spells that burn
//! ```
//! For instructions, compare `perf stat -e instructions:u split_cost cascade one ...` with the same
//! for a plain `ball`. With `--features profile` the table also has the rays asked for and those the limits kept back.
use harness::cascade::{
    Explode, Scene, TICKS, TRIGGERS, Work, chain, points, rebound, run, stage, tables, worst,
};
use std::time::Instant;

const SCENES: [(&str, Scene); 4] = [
    ("practice", Scene::Practice),
    ("duel", Scene::Duel),
    ("live2", Scene::Live(2)),
    ("live6", Scene::Live(6)),
];
/// Tenths of a degree above level.
const AIM: i32 = 300;

fn head(times: bool) {
    print!(
        "spell | scene | ticks | casts | peak | flown | spawned | asked | over cast | over bodies"
    );
    print!(" | explosions | chunks | cells | snapshot+");
    println!(
        "{}",
        if times {
            " | worst ms | 30 worst | over 8 ms | over 16 ms | guide ms"
        } else {
            ""
        }
    );
}

fn row(name: &str, scene: &str, w: &Work) -> String {
    format!(
        "{name} | {scene} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}",
        w.ticks,
        w.casts,
        w.peak,
        w.flown,
        w.spawned,
        w.launches,
        w.over_allowance,
        w.over_bodies,
        w.explosions,
        w.chunks,
        w.cells,
        w.snapshot
    )
}

pub fn main(args: &[String]) {
    let t = tables();
    match args.first().map(String::as_str) {
        Some("search") => search(candidates()),
        Some("fire") => search(burning()),
        Some("one") => {
            let recipe = args.get(1).expect("a recipe");
            let scene = args.get(2).map_or("practice", String::as_str);
            let at = SCENES.iter().find(|(n, _)| *n == scene).expect("a scene").1;
            let mut sim = stage(&t, at, recipe).unwrap();
            let mode = args.get(3).map(String::as_str);
            head(false);
            let w = run(&mut sim, AIM, TICKS, mode == Some("again"), |f| f());
            println!(
                "{} points | {}",
                points(&t, recipe).unwrap(),
                row(recipe, scene, &w)
            );
            println!("hash {:016x}", w.hash);
        }
        mode => {
            let times = mode != Some("counts");
            head(times);
            for (name, recipe) in worst() {
                for (scene, at) in SCENES {
                    for again in [false, true] {
                        // Only practice has no cooldowns.
                        if again && at != Scene::Practice {
                            continue;
                        }
                        let mut sim = stage(&t, at, &recipe).unwrap();
                        let mut path = sim::ShotPreview::default();
                        let aim = agent::angle_from_decideg(AIM);
                        let mut guide = f64::MAX;
                        for _ in 0..5 {
                            let clock = Instant::now();
                            let _ =
                                sim.preview_guide(sim::ArtificerId(0), 0, aim, 100, 36, &mut path);
                            guide = guide.min(clock.elapsed().as_secs_f64() * 1e3);
                        }
                        let mut ms = vec![];
                        let w = run(&mut sim, AIM, TICKS, again, |f| {
                            let clock = Instant::now();
                            f();
                            ms.push(clock.elapsed().as_secs_f64() * 1e3);
                        });
                        let scene = format!("{scene}{}", if again { " again" } else { "" });
                        print!("{}", row(name, &scene, &w));
                        if times {
                            let over = |limit: f64| ms.iter().filter(|m| **m > limit).count();
                            let (over8, over16) = (over(8.0), over(16.0));
                            ms.sort_by(|a, b| b.total_cmp(a));
                            let slowest = ms.len().min(30);
                            print!(
                                " | {:.2} | {:.2} | {over8} | {over16} | {guide:.2}",
                                ms[0],
                                ms[..slowest].iter().sum::<f64>() / slowest as f64
                            );
                        }
                        println!();
                    }
                }
            }
        }
    }
}

/// Buys rays until 100 points are gone, always for the stage furthest behind its share.
fn fill(shares: &[usize], build: &dyn Fn(&[usize]) -> String) -> Option<Vec<usize>> {
    let t = tables();
    let fits = |rays: &[usize]| points(&t, &build(rays)).is_some_and(|p| p <= 100);
    let mut rays = vec![2; shares.len()];
    if !fits(&rays) {
        return None;
    }
    let mut open: Vec<usize> = (0..shares.len()).collect();
    while !open.is_empty() {
        let i = *(open.iter())
            .min_by_key(|&&i| (rays[i] * 1000 / shares[i], i))
            .expect("not empty");
        rays[i] += 1;
        if !fits(&rays) {
            rays[i] -= 1;
            open.retain(|o| *o != i);
        }
    }
    Some(rays)
}

/// Every named spell of the family, and the ways to divide the points that promise most Balls.
fn candidates() -> Vec<(String, String)> {
    let t = tables();
    let mut out: Vec<(String, String)> = vec![];
    for trigger in TRIGGERS {
        for shape in ["split", "split_ring"] {
            for explode in [Explode::No, Explode::Last(0), Explode::Every(0)] {
                for bounces in if trigger == "on_bounce" { 1..=3 } else { 1..=1 } {
                    let build = |rays: &[usize]| chain(rays, trigger, shape, explode, bounces);
                    let kind = format!("{trigger}x{bounces} {shape} {explode:?}");
                    for stages in 3..=5usize {
                        let even = vec![1; stages];
                        let front: Vec<_> = (0..stages).map(|i| 1 << (stages - i)).collect();
                        let back: Vec<_> = (0..stages).map(|i| 1 << (i + 1)).collect();
                        for (name, shares) in [("even", &even), ("front", &front), ("back", &back)]
                        {
                            if let Some(rays) = fill(shares, &build) {
                                out.push((format!("{kind} {name} {rays:?}"), build(&rays)));
                            }
                        }
                        // All divisions, by the Balls they would launch with no limits at all.
                        let mut all = vec![];
                        let mut rays = vec![2usize; stages];
                        'next: loop {
                            // The last stage takes what is left.
                            let last = stages - 1;
                            rays[last] = 2;
                            let used = points(&t, &build(&rays)).unwrap_or(u16::MAX);
                            if used <= 100 {
                                rays[last] += usize::from(100 - used);
                                let mut now = 1;
                                let mut balls = 0;
                                for (i, n) in rays.iter().enumerate() {
                                    now *= n * if i > 0 { bounces } else { 1 };
                                    balls += now;
                                }
                                all.push((balls, rays.clone()));
                            }
                            let step = |n: usize| n + (n / 6).max(1);
                            for i in (0..last).rev() {
                                rays[i] = step(rays[i]);
                                for r in &mut rays[i + 1..] {
                                    *r = 2;
                                }
                                if points(&t, &build(&rays)).is_some_and(|p| p <= 100) {
                                    continue 'next;
                                }
                            }
                            break;
                        }
                        all.sort_by(|a, b| b.cmp(a));
                        for (_, rays) in all.into_iter().take(6) {
                            out.push((format!("{kind} most {rays:?}"), build(&rays)));
                        }
                    }
                }
            }
        }
    }
    for shape in ["split", "split_ring"] {
        for explosive in [None, Some(0), Some(20)] {
            for ways in 2..=95 {
                let bounces = (1..=95usize)
                    .take_while(|b| {
                        points(&t, &rebound(*b, ways, shape, explosive)).is_some_and(|p| p <= 100)
                    })
                    .last();
                // The first few numbers of ways one by one, then in steps.
                if let Some(b) = bounces.filter(|_| ways < 12 || ways % 6 == 0) {
                    out.push((
                        format!("rebound {shape} size={explosive:?} {ways} ways, {b} bounces"),
                        rebound(b, ways, shape, explosive),
                    ));
                }
            }
        }
    }
    out.dedup_by(|a, b| a.1 == b.1);
    out
}

/// The spells of the family with fire in them: an element, a Trail, or both, with and without
/// Explode, on every stage or only on the last.
fn burning() -> Vec<(String, String)> {
    let t = tables();
    let fits = |r: &str| points(&t, r).is_some_and(|p| p <= 100);
    let mut out = vec![];
    let runes = [
        "element:Fire",
        "element:Lava",
        "element:Oil",
        "trail",
        "element:Fire trail",
        "element:Lava trail",
        "element:Oil trail",
        "element:Fire explosive",
        "element:Lava explosive",
        "element:Oil explosive",
        "element:Fire trail explosive",
        "element:Lava trail explosive",
        "explosive",
    ];
    // Puts the runes after a Ball, which is where they belong to it.
    let dress = |recipe: &str, runes: &str, every: bool| {
        let parts: Vec<_> = recipe.split("ball").skip(1).collect();
        let last = parts.len() - 1;
        let mut s = String::new();
        for (i, rest) in parts.iter().enumerate() {
            s += "ball";
            if every || i == last {
                s += &format!(" {runes}");
            }
            s += rest;
        }
        s
    };
    for runes in runes {
        for shape in ["split", "split_ring"] {
            for every in [true, false] {
                let build = |rays: &[usize]| {
                    dress(
                        &chain(rays, "on_bounce", shape, Explode::No, 3),
                        runes,
                        every,
                    )
                };
                let fits = |rays: &[usize]| points(&t, &build(rays)).is_some_and(|p| p <= 100);
                // The front stages, as in the worst chains found, and as many rays at the end as
                // the points allow.
                for front in [
                    &[2usize, 2, 2, 2][..],
                    &[2, 2, 2, 3],
                    &[2, 2, 3, 2],
                    &[2, 3, 2],
                    &[3, 2, 4],
                    &[2, 2, 2],
                    &[2, 2, 5],
                    &[3, 4],
                    &[5, 6],
                ] {
                    let with = |n: usize| [front, &[n]].concat();
                    if let Some(n) = (2..=60).take_while(|n| fits(&with(*n))).last() {
                        let where_ = if every { "every" } else { "last" };
                        let rays = with(n);
                        out.push((
                            format!("chain {shape} {rays:?} {runes} on {where_}"),
                            build(&rays),
                        ));
                    }
                }
            }
            for ways in [2usize, 3, 5, 9, 14, 20, 30, 42, 54] {
                for size in [0usize, 10, 20] {
                    let build = |b: usize| {
                        let sized = format!("{runes}{}", " size_up".repeat(size));
                        dress(&rebound(b, ways, shape, None), &sized, true)
                    };
                    if let Some(b) = (1..=95).take_while(|b| fits(&build(*b))).last() {
                        let name = format!(
                            "rebound {shape} {ways} ways, {b} bounces, size {size}, {runes}"
                        );
                        out.push((name, build(b)));
                    }
                }
            }
        }
    }
    out
}

type Count = fn(&Work) -> u64;

fn search(all: Vec<(String, String)>) {
    eprintln!("{} spells", all.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new(vec![]);
    let look = || {
        let t = tables();
        while let Some((name, recipe)) =
            all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
        {
            let mut sim = stage(&t, Scene::Practice, recipe).unwrap();
            let w = run(&mut sim, AIM, TICKS, false, |f| f());
            found.lock().unwrap().push((name, recipe, w));
        }
    };
    #[cfg(target_family = "wasm")]
    look();
    #[cfg(not(target_family = "wasm"))]
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(look);
        }
    });
    let mut found = found.into_inner().unwrap();
    head(false);
    let by: [(&str, Count); 5] = [
        ("bodies flown", |w| w.flown),
        ("rays asked for", |w| w.launches),
        ("explosions", |w| u64::from(w.explosions)),
        ("chunks", |w| w.chunks),
        ("changed cells", |w| w.cells),
    ];
    for (what, key) in by {
        println!("\nmost {what}");
        found.sort_by(|a, b| (key(&b.2), a.0).cmp(&(key(&a.2), b.0)));
        for (name, _, w) in found.iter().take(12) {
            println!("{}", row(name, "practice", w));
        }
    }
    println!("\nall");
    found.sort_by_key(|f| f.0.clone());
    for (name, recipe, w) in &found {
        println!("{} | {recipe}", row(name, "practice", w));
    }
}
