#![forbid(unsafe_code)]
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()).unwrap_or("status") {
        "status" => {
            let st = laptop_platform_profiles::probe();
            println!("vendor={} driver={:?}", st.vendor, st.driver);
            println!(
                "interface={} current={:?} choices={:?}",
                st.interface_present, st.current, st.choices
            );
            for n in &st.notes {
                println!("note: {n}");
            }
        }
        "power" => {
            for (name, info) in laptop_platform_profiles::power_context() {
                println!("{name}: {info}");
            }
        }
        _ => println!("usage: {} [status|power]", args[0]),
    }
}
