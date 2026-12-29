//! Runs a session without a window and prints what happens. Usage: watch IP SECONDS OUT.h264 [PASSCODE [BANDWIDTH]]
use openaurga_client::{Options, input::InputEvent, Client, Event, Target};
use std::{io::Write, thread::sleep, time::{Duration, Instant}};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut out = std::fs::File::create(&a[3]).unwrap();
    let target = Target { ip: a[1].parse().unwrap(), id: None, passcode: a.get(4).cloned().unwrap_or_default() };
    let begin = Instant::now();
    let (mut frames, mut last) = (0, begin);
    let client = Client::start(target, Options { sound: true, input: true, quality: a.get(5).and_then(|q| q.parse().ok()) }, move |e| match e {
        Event::Video { data, at } => {
            frames += 1;
            if at - last > Duration::from_millis(60) {
                println!("{:.2} gap of {} ms", (at - begin).as_secs_f64(), (at - last).as_millis());
            }
            last = at;
            out.write_all(&data).unwrap();
        }
        Event::Audio(_) => {}
        Event::Stats(s) => println!("{:.2} delivered {frames} {s:?}", begin.elapsed().as_secs_f64()),
        Event::Stream { parameter_sets, .. } => {
            println!("stream");
            out.write_all(&parameter_sets).unwrap();
        }
        e => println!("{:.2} {e:?}", begin.elapsed().as_secs_f64()),
    })
    .unwrap();
    for i in 0..a[2].parse::<u16>().unwrap() * 100 {
        client.input(InputEvent::Mouse { buttons: 0, x: i, y: i, wheel: 0 });
        sleep(Duration::from_millis(10));
    }
    drop(client);
    println!("closed after {:.2}", begin.elapsed().as_secs_f64());
}
