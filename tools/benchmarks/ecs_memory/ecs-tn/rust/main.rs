// The same typed sparse-set ECS as `projects/ecs-tn/src/ecs.tn`, in Rust, as
// the reference point for the measurements. It is the algorithm of
// `<external-ecs-checkout>` (sparse set per component,
// queries over the smallest storage) with the storage static instead of keyed
// by `TypeId`/`dyn Any`, which is what the TypedNative port can express.
//
// One binary, one case per argument, so the harness times one process per
// measurement exactly as it does for the TypedNative build.
//
//   rustc -O -o ecs-rs.exe main.rs
//   ./ecs-rs.exe mutate_place
use std::env;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Position {
    x: f32,
    y: f32,
}

#[derive(Clone, Copy)]
struct Velocity {
    dx: f32,
    dy: f32,
}

#[derive(Clone, Copy)]
struct Player {
    health: u8,
    level: u8,
}

#[derive(Clone, Copy)]
struct Transform {
    m: [f32; 16],
}

struct SparseSet<T> {
    sparse: Vec<u32>,
    dense: Vec<T>,
    dtoe: Vec<u32>,
}

impl<T> SparseSet<T> {
    fn new() -> Self {
        SparseSet {
            sparse: Vec::new(),
            dense: Vec::new(),
            dtoe: Vec::new(),
        }
    }

    fn len(&self) -> usize {
        self.dense.len()
    }

    fn index_of(&self, e: u32) -> Option<usize> {
        let d = *self.sparse.get(e as usize)? as usize;
        if self.dtoe.get(d).copied() == Some(e) {
            Some(d)
        } else {
            None
        }
    }

    fn entity_at(&self, i: usize) -> u32 {
        self.dtoe[i]
    }

    fn add(&mut self, e: u32, value: T) {
        let ei = e as usize;
        if ei >= self.sparse.len() {
            self.sparse.resize(ei + 1, 0);
        }
        self.sparse[ei] = self.dense.len() as u32;
        self.dense.push(value);
        self.dtoe.push(e);
    }

    fn read_at(&self, i: usize) -> Option<&T> {
        self.dense.get(i)
    }

    fn write_at(&mut self, i: usize, value: T) {
        self.dense[i] = value;
    }
}

struct World {
    positions: SparseSet<Position>,
    velocities: SparseSet<Velocity>,
    players: SparseSet<Player>,
    transforms: SparseSet<Transform>,
    entities: Vec<u32>,
}

impl World {
    fn new() -> Self {
        World {
            positions: SparseSet::new(),
            velocities: SparseSet::new(),
            players: SparseSet::new(),
            transforms: SparseSet::new(),
            entities: Vec::new(),
        }
    }

    fn spawn(&mut self) -> u32 {
        let e = self.entities.len() as u32;
        self.entities.push(e);
        e
    }

    // The plan: iterate the primary storage (positions) and keep the dense index
    // of every entity that also has a velocity.
    fn query_pv(&self) -> Query {
        let mut pairs: Vec<u32> = Vec::new();
        for i in 0..self.positions.len() {
            let e = self.positions.entity_at(i);
            if let Some(d) = self.velocities.index_of(e) {
                pairs.push(i as u32);
                pairs.push(d as u32);
            }
        }
        Query { pairs }
    }

    fn position_of(&self, e: u32) -> Option<&Position> {
        let i = self.positions.index_of(e)?;
        self.positions.read_at(i)
    }
}

struct Query {
    pairs: Vec<u32>,
}

impl Query {
    fn len(&self) -> usize {
        self.pairs.len() / 2
    }
}

fn build_world(n: usize) -> World {
    let mut w = World::new();
    for i in 0..n {
        let e = w.spawn();
        w.positions.add(
            e,
            Position {
                x: i as f32,
                y: i as f32,
            },
        );
        if i % 2 == 0 {
            w.velocities.add(e, Velocity { dx: 1.0, dy: 1.0 });
        }
        if i % 4 == 0 {
            w.players.add(e, Player { health: 100, level: 0 });
        }
        if i % 8 == 0 {
            w.transforms.add(e, Transform { m: [1.0; 16] });
        }
    }
    w
}

fn movement_place(w: &mut World, q: &Query) {
    for i in 0..q.len() {
        let pi = q.pairs[i * 2] as usize;
        let vi = q.pairs[i * 2 + 1] as usize;
        let p = &mut w.positions.dense[pi];
        let v = &w.velocities.dense[vi];
        p.x = p.x + v.dx;
        p.y = p.y + v.dy;
    }
}

fn movement_copy(w: &mut World, q: &Query) {
    for i in 0..q.len() {
        let pi = q.pairs[i * 2] as usize;
        let vi = q.pairs[i * 2 + 1] as usize;
        let p = w.positions.dense[pi];
        let v = w.velocities.dense[vi];
        let moved = Position {
            x: p.x + v.dx,
            y: p.y + v.dy,
        };
        w.positions.write_at(pi, moved);
    }
}

fn transform_place(w: &mut World) {
    for t in w.transforms.dense.iter_mut() {
        t.m[0] = t.m[0] + 1.0;
        t.m[5] = t.m[5] + 1.0;
        t.m[10] = t.m[10] + 1.0;
        t.m[15] = t.m[15] + 1.0;
    }
}

fn transform_copy(w: &mut World) {
    let n = w.transforms.len();
    for i in 0..n {
        let t = *w.transforms.read_at(i).unwrap();
        let mut m = t.m;
        m[0] = m[0] + 1.0;
        m[5] = m[5] + 1.0;
        m[10] = m[10] + 1.0;
        m[15] = m[15] + 1.0;
        w.transforms.write_at(i, Transform { m: m });
    }
}

fn position_sum(w: &World) -> f32 {
    let mut sum = 0.0;
    for p in w.positions.dense.iter() {
        sum = sum + p.x;
    }
    sum
}

fn pv_sum(w: &World, q: &Query) -> f32 {
    let mut sum = 0.0;
    for i in 0..q.len() {
        let pi = q.pairs[i * 2] as usize;
        let vi = q.pairs[i * 2 + 1] as usize;
        sum = sum + w.positions.dense[pi].x + w.velocities.dense[vi].dx;
    }
    sum
}

fn pvp_sum(w: &World) -> f32 {
    let mut sum = 0.0;
    for i in 0..w.players.len() {
        let e = w.players.entity_at(i);
        if let (Some(pi), Some(vi)) = (w.positions.index_of(e), w.velocities.index_of(e)) {
            let p = w.positions.read_at(pi).unwrap();
            let v = w.velocities.read_at(vi).unwrap();
            sum = sum + p.x + v.dx;
        }
    }
    sum
}

const ENTITIES: usize = 100_000;

fn main() {
    let case = env::args().nth(1).unwrap_or_else(|| "mutate_place".to_string());
    match case.as_str() {
        "insert" => {
            let t0 = Instant::now();
            let t1 = t0;
            let mut count = 0;
            let mut positions = 0;
            let mut velocities = 0;
            let mut players = 0;
            let mut transforms = 0;
            for _ in 0..5 {
                let w = build_world(ENTITIES);
                count += w.entities.len();
                positions += w.positions.len();
                velocities += w.velocities.len();
                players += w.players.len();
                transforms += w.transforms.len();
            }
            let t2 = Instant::now();
            println!(
                "insert_entities entities={} positions={} velocities={} players={} transforms={}",
                count, positions, velocities, players, transforms
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "query_position" => {
            let t0 = Instant::now();
            let w = build_world(ENTITIES);
            let t1 = Instant::now();
            let mut sum = 0.0;
            for _ in 0..50 {
                sum += position_sum(&w);
            }
            let t2 = Instant::now();
            println!(
                "query_position hits={} sum={}",
                w.positions.len() * 50,
                sum
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "query_pv" => {
            let t0 = Instant::now();
            let w = build_world(ENTITIES);
            let t1 = Instant::now();
            let q = w.query_pv();
            let mut sum = 0.0;
            for _ in 0..200 {
                sum += pv_sum(&w, &q);
            }
            let t2 = Instant::now();
            println!(
                "query_position_velocity hits={} sum={}",
                q.len() * 200,
                sum
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "query_pvp" => {
            let t0 = Instant::now();
            let w = build_world(ENTITIES);
            let t1 = Instant::now();
            let mut sum = 0.0;
            for _ in 0..50 {
                sum += pvp_sum(&w);
            }
            let t2 = Instant::now();
            println!(
                "query_position_velocity_player hits={} sum={}",
                w.players.len() * 50,
                sum
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "plan" => {
            let t0 = Instant::now();
            let w = build_world(ENTITIES);
            let t1 = Instant::now();
            let mut total = 0;
            for _ in 0..200 {
                let q = w.query_pv();
                total += q.len();
            }
            let t2 = Instant::now();
            println!("build_plan matches={}", total);
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "mutate_place" => {
            let t0 = Instant::now();
            let mut w = build_world(ENTITIES);
            let t1 = Instant::now();
            let q = w.query_pv();
            for _ in 0..300 {
                movement_place(&mut w, &q);
            }
            let t2 = Instant::now();
            println!(
                "query_mut_place updates={} checksum={}",
                q.len() * 300,
                w.position_of(0).map(|p| p.x).unwrap_or(-1.0)
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "mutate_copy" => {
            let t0 = Instant::now();
            let mut w = build_world(ENTITIES);
            let t1 = Instant::now();
            let q = w.query_pv();
            for _ in 0..300 {
                movement_copy(&mut w, &q);
            }
            let t2 = Instant::now();
            println!(
                "query_mut_copy updates={} checksum={}",
                q.len() * 300,
                w.position_of(0).map(|p| p.x).unwrap_or(-1.0)
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "transform_place" => {
            let t0 = Instant::now();
            let mut w = build_world(ENTITIES);
            let t1 = Instant::now();
            for _ in 0..200 {
                transform_place(&mut w);
            }
            let t2 = Instant::now();
            println!(
                "transform_place updates={} checksum={}",
                w.transforms.len() * 200,
                w.transforms.read_at(0).map(|t| t.m[0] + t.m[15]).unwrap_or(-1.0)
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "transform_copy" => {
            let t0 = Instant::now();
            let mut w = build_world(ENTITIES);
            let t1 = Instant::now();
            for _ in 0..200 {
                transform_copy(&mut w);
            }
            let t2 = Instant::now();
            println!(
                "transform_copy updates={} checksum={}",
                w.transforms.len() * 200,
                w.transforms.read_at(0).map(|t| t.m[0] + t.m[15]).unwrap_or(-1.0)
            );
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        other => {
            eprintln!("unknown case: {}", other);
            std::process::exit(2);
        }
    }
}
