//! Prints how long each part takes to open and what this machine reports one second later:
//! `cargo run -p latexo-sensors --example probe`.

use std::time::Instant;

use latexo_sensors::Wants;

fn main() {
    let started = Instant::now();
    let Ok(mut sampler) = latexo_sensors::Sampler::new() else {
        eprintln!("could not read the system information");
        return;
    };
    println!("basics open after {:?}", started.elapsed());
    while let Some(part) = sampler.open_next() {
        println!("{part:?} open after {:?}", started.elapsed());
    }
    println!("{:#?}", sampler.system_info());
    std::thread::sleep(std::time::Duration::from_secs(1));
    let read = Instant::now();
    let sample = sampler.sample(Wants::default());
    println!("one sample takes {:?}", read.elapsed());
    println!("{} processes", sample.processes.len());
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let read = Instant::now();
        let details = Wants {
            process_details: true,
            ..Wants::default()
        };
        let sample = sampler.sample(details);
        println!("one with every column takes {:?}", read.elapsed());
        let own = sample.processes.iter().filter(|p| p.network.is_some());
        println!("{} processes tell their network", own.count());
        if let Some(traffic) = &sample.traffic {
            println!("{:#?}", traffic.programs);
        }
    }
    let mut busiest = latexo_core::busiest::Busiest::new(1);
    busiest.push(0.0, &sample.processes, sample.cpu.cores.len());
    print!("{}", busiest.to_text());
    println!("{:#?}", sampler.capabilities(&sample));
    let sample = latexo_core::Sample {
        processes: Default::default(),
        ..sample
    };
    println!("{sample:#?}");
}
