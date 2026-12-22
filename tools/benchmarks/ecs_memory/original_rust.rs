// Adapter over the UNCHANGED too_real_engine library's public API.
// It deliberately preserves dynamic storage lookup and per-pass query creation.
use std::time::Instant;
use too_real_engine::World;

struct Position { x: f32, y: f32 }
struct Velocity { dx: f32, dy: f32 }
struct Player { _health: u8, _level: u8 }
struct Transform { _m: [f32; 16] }

fn build_world(n: usize) -> World {
    let mut w = World::new();
    for i in 0..n {
        let e = w.new_entity().1;
        w.add_component(e, Position { x: i as f32, y: i as f32 });
        if i % 2 == 0 { w.add_component(e, Velocity { dx: 1.0, dy: 1.0 }); }
        if i % 4 == 0 { w.add_component(e, Player { _health: 100, _level: 0 }); }
        if i % 8 == 0 { w.add_component(e, Transform { _m: [1.0; 16] }); }
    }
    w
}

fn movement(w: &mut World) {
    // Distinct types satisfy the original library's mutable-query precondition.
    for (_, (p, v)) in w.query_mut::<(&mut Position, &mut Velocity)>() {
        p.x += v.dx;
        p.y += v.dy;
    }
}

enum Output {
    Insert([usize; 5]), Churn(f32), Mutation(f32), Query(&'static str, u64, f32),
}

fn main() {
    let case = std::env::args().nth(1).expect("case");
    let t0 = Instant::now();
    let mut w = if case == "insert" || case == "churn" { None } else { Some(build_world(100000)) };
    let t1 = Instant::now();
    let c1 = ALLOCS.load(Ordering::Relaxed);
    let f1 = FREES.load(Ordering::Relaxed);
    // Store output until timing ends, so printing is not part of the workload.
    let output = match case.as_str() {
        "insert" => {
            let mut counts = [0usize; 5];
            for _ in 0..5 {
                let mut w = build_world(100000);
                opaque(&mut w);
                counts[0] += w.entities().len();
                counts[1] += w.get_by_type::<Position>().unwrap().len();
                counts[2] += w.get_by_type::<Velocity>().unwrap().len();
                counts[3] += w.get_by_type::<Player>().unwrap().len();
                counts[4] += w.get_by_type::<Transform>().unwrap().len();
            }
            Output::Insert(counts)
        }
        "churn" => {
            let mut checksum = 0.0f32;
            for _ in 0..80 {
                let mut w = build_world(50000);
                movement(&mut w);
                opaque(&mut w);
                checksum += w.get_component::<Position>(0).unwrap().x;
            }
            Output::Churn(checksum)
        }
        "mutate_place" => {
            let w = w.as_mut().unwrap();
            for _ in 0..300 { movement(w); }
            opaque(w);
            Output::Mutation(w.get_component::<Position>(0).unwrap().x)
        }
        "query_position" | "query_pv" | "query_pvp" => {
            let w = w.as_mut().unwrap();
            let mut sum = 0.0f32;
            let repetitions = if case == "query_pv" { 200 } else { 50 };
            for _ in 0..repetitions {
                opaque(w);
                let mut pass = 0.0f32;
                match case.as_str() {
                    "query_position" => for (_, p) in w.query::<&Position>() { pass += p.x; },
                    "query_pv" => for (_, (p, v)) in w.query::<(&Position, &Velocity)>() { pass = pass + p.x + v.dx; },
                    _ => for (_, (p, v, _)) in w.query::<(&Position, &Velocity, &Player)>() { pass = pass + p.x + v.dx; },
                }
                sum += pass;
            }
            let (label, hits) = match case.as_str() {
                "query_position" => ("query_position", 5000000),
                "query_pv" => ("query_position_velocity", 10000000),
                _ => ("query_position_velocity_player", 1250000),
            };
            Output::Query(label, hits, sum)
        }
        _ => panic!("unsupported original-library case"),
    };
    let t2 = Instant::now();
    let c2 = ALLOCS.load(Ordering::Relaxed);
    let f2 = FREES.load(Ordering::Relaxed);
    match output {
        Output::Insert(c) => println!("insert_entities entities={} positions={} velocities={} players={} transforms={}", c[0], c[1], c[2], c[3], c[4]),
        Output::Churn(c) => println!("ecs_churn worlds=80 entities=4000000 checksum={c}"),
        Output::Mutation(c) => println!("query_mut_place updates=15000000 checksum={c}"),
        Output::Query(label, hits, sum) => println!("{label} hits={hits} sum={sum}"),
    }
    measured_report(t0, t1, t2, c1, f1, c2, f2);
}
