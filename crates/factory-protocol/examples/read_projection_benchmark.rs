//! Offline adapter benchmark, NOT an HTTP/PostgreSQL or production benchmark.
//! Run: cargo run --locked -p factory-protocol --example read_projection_benchmark
use factory_core::native_archive::NativeArchiveMessage;
use factory_protocol::directs::{assistant_decision, pending_turn_decision};
use serde_json::{json, Value};
use std::{sync::Arc, time::Instant};

struct Fixture {
    stored: Vec<Vec<Value>>,
    facts: Vec<Vec<(bool, String, bool)>>,
    bytes: usize,
}

fn fixture() -> Fixture {
    let mut stored = vec![];
    let mut facts = vec![];
    let mut bytes = 0;
    for chat in 0..24 {
        let mut messages = vec![];
        let mut projected = vec![];
        for turn in 0..12 {
            let offer = if turn == 2 && chat % 2 == 0 {
                "Optimierung fortsetzen.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"
            } else {
                "Antwort abgeschlossen."
            };
            let signal = turn == 3 && chat % 3 == 0;
            let wire = json!({"id":format!("message_{turn}"),"type":"assistant","finish":"stop",
                "content":[{"type":"tool","id":format!("tool_{turn}"),"name":"read",
                    "state":{"status":"completed","input":{"path":"synthetic"},"output":"x".repeat(32*1024)}},
                    {"type":"text","text":offer},
                    {"type":"tool","id":format!("signal_{turn}"),"name":"factory_turn_signal",
                         "state":{"status":"completed","input":{"status":if signal {"needs_input"} else {"completed"}}}}]});
            let native = NativeArchiveMessage::from_wire(&wire).unwrap().to_storage();
            bytes += serde_json::to_vec(&native).unwrap().len();
            messages.push(native);
            projected.push((true, offer.into(), signal));
        }
        stored.push(messages);
        facts.push(projected);
    }
    Fixture {
        stored,
        facts,
        bytes,
    }
}

fn run(fixture: &Fixture, projection: bool) -> Vec<bool> {
    if projection {
        fixture
            .facts
            .iter()
            .map(|messages| {
                messages
                    .iter()
                    .any(|(stopped, text, signal)| assistant_decision(*stopped, text, *signal))
            })
            .collect()
    } else {
        fixture
            .stored
            .iter()
            .map(|messages| {
                let messages = messages
                    .iter()
                    .map(|stored| {
                        NativeArchiveMessage::from_storage(stored)
                            .unwrap()
                            .into_wire()
                    })
                    .collect::<Vec<_>>();
                pending_turn_decision(&messages, "")
            })
            .collect()
    }
}

fn measure(fixture: Arc<Fixture>, clients: usize, projection: bool) -> Value {
    let started = Instant::now();
    let workers = (0..clients)
        .map(|_| {
            let fixture = fixture.clone();
            std::thread::spawn(move || {
                let mut timings = vec![];
                let mut bytes = 0;
                for _ in 0..20 {
                    let at = Instant::now();
                    let decisions = run(&fixture, projection);
                    bytes = serde_json::to_vec(&decisions).unwrap().len();
                    std::hint::black_box(decisions);
                    timings.push(at.elapsed().as_nanos());
                }
                (timings, bytes)
            })
        })
        .collect::<Vec<_>>();
    let mut times = vec![];
    let mut bytes = 0;
    for worker in workers {
        let (samples, size) = worker.join().unwrap();
        times.extend(samples);
        bytes = size;
    }
    times.sort_unstable();
    json!({"clients":clients,"mode":if projection {"facts"} else {"native_reconstruction"},
        "samples":times.len(),"p50_us":times[(times.len()-1)/2] as f64/1000.,
        "p95_us":times[(times.len()*95).div_ceil(100)-1] as f64/1000.,
        "wall_ms":started.elapsed().as_millis(),"decision_response_bytes":bytes,
        "native_fixture_bytes":fixture.bytes,
        "database_queries":null,"http_requests":0,"network_time_ms":null})
}

fn main() {
    let fixture = Arc::new(fixture());
    assert_eq!(run(&fixture, false), run(&fixture, true));
    // Warm both implementations before measuring, using identical facts.
    std::hint::black_box(run(&fixture, false));
    std::hint::black_box(run(&fixture, true));
    for clients in [1, 4] {
        for projection in [false, true] {
            println!("{}", measure(fixture.clone(), clients, projection));
        }
    }
}
